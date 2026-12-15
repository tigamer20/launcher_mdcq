//! Noël, Pâques, Printemps, Été, Automne and Halloween: a small particle field plus a few painted elements per
//! theme, all batched into one mesh per frame (cheap: well under 1 ms). Same look as src/renderer/themes in Electron.
use crate::themes::Theme;
use eframe::egui::{self, pos2, vec2, Color32, Mesh, Pos2, Rect, Stroke, Vec2};
use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;
use std::time::Duration;

#[derive(Clone, Copy)]
struct Part {
    x: f32, y: f32, vx: f32, vy: f32,
    /// Rotation and its speed (radians), and the "flip" angle whose cosine squashes the shape (a leaf turning over).
    rot: f32, spin: f32, flip: f32, flip_speed: f32,
    size: f32, phase: f32, color: Color32, kind: u8,
    /// Seconds left resting on the ground (leaves), 0 while falling.
    rest: f32,
}

#[derive(Default)]
pub(in crate::app) struct Field {
    parts: Vec<Part>,
    rng: u32,
    last: Option<f64>,
    rect: Option<Rect>,
    theme: Option<Theme>,
    amount: usize,
    /// The theme's own clock (slowed down in reduced motion).
    time: f32,
    wind: f32,
    gust_until: f32,
    next_gust: f32,
    flicker_until: f32,
    next_flicker: f32,
    pub(super) perf: super::Perf,
}

pub(super) const CHRISTMAS: [Color32; 4] = [Color32::from_rgb(255, 72, 72), Color32::from_rgb(70, 220, 110), Color32::from_rgb(255, 200, 70), Color32::from_rgb(90, 165, 255)];
pub(super) const PASTELS: [Color32; 6] = [Color32::from_rgb(205, 185, 255), Color32::from_rgb(170, 236, 200), Color32::from_rgb(255, 207, 170), Color32::from_rgb(255, 240, 160), Color32::from_rgb(170, 215, 255), Color32::from_rgb(255, 190, 222)];
pub(super) const BLOSSOMS: [Color32; 4] = [Color32::from_rgb(255, 183, 197), Color32::from_rgb(255, 208, 218), Color32::from_rgb(248, 158, 184), Color32::from_rgb(255, 232, 238)];
pub(super) const LEAVES: [Color32; 5] = [Color32::from_rgb(214, 92, 32), Color32::from_rgb(186, 48, 30), Color32::from_rgb(232, 150, 40), Color32::from_rgb(140, 78, 40), Color32::from_rgb(245, 182, 60)];

impl Field {
    pub(super) fn reset(&mut self) {
        self.theme = None;
        self.last = None;
    }

    fn rnd(&mut self) -> f32 {
        super::super::rand_unit(&mut self.rng)
    }

    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.rnd()
    }

    // Kept out of draw_theme: inlining the three renderers into one function made LLVM overflow its stack when
    // compiling for Windows (release build), so each renderer stays a separate function.
    #[inline(never)]
    pub(super) fn draw(&mut self, ctx: &egui::Context, painter: &egui::Painter, theme: Theme, amount: usize, speed: f32, exclude: &[Rect]) {
        let rect = painter.clip_rect();
        if rect.width() < 1.0 || rect.height() < 1.0 { return; }
        let now = ctx.input(|i| i.time);
        let dt = self.last.replace(now).map_or(1.0 / 60.0, |last| (now - last).clamp(0.0, 0.05)) as f32 * speed;
        if self.theme != Some(theme) || self.amount != amount || self.rect != Some(rect) { self.init(theme, amount, rect); }
        self.time += dt;
        let still = speed < 1.0;
        let mut mesh = Mesh::default();
        match theme {
            Theme::Christmas => self.christmas(painter, &mut mesh, rect, dt, still, exclude),
            Theme::Easter => self.easter(&mut mesh, rect, dt, still, exclude),
            Theme::Spring => self.spring(painter, &mut mesh, rect, dt, exclude),
            Theme::Summer => self.summer(&mut mesh, rect, dt, still, exclude),
            Theme::Fall => self.fall(&mut mesh, rect, dt, exclude),
            Theme::Halloween => self.halloween(&mut mesh, rect, dt, still, exclude),
            Theme::Winter => {}
        }
        painter.add(egui::Shape::mesh(mesh));
        ctx.request_repaint_after(Duration::from_millis(if still { 50 } else { 16 }));
    }

    fn init(&mut self, theme: Theme, amount: usize, rect: Rect) {
        self.theme = Some(theme);
        self.amount = amount;
        self.rect = Some(rect);
        if self.rng == 0 { self.rng = 0x5eed_7e3a; }
        self.parts.clear();
        self.wind = 0.3;
        self.next_gust = self.time + 4.0;
        self.next_flicker = self.time + 5.0;
        let count = |counts: [usize; 3]| counts[amount.min(2)];
        match theme {
            Theme::Christmas => {
                for _ in 0..count([45, 110, 200]) { let p = self.snowflake(rect, true); self.parts.push(p); }
                for _ in 0..6 {
                    let p = Part { kind: 1, x: self.range(rect.left() + 40.0, rect.right() - 40.0), y: self.range(rect.top() + 50.0, rect.top() + rect.height() * 0.55), size: self.range(6.0, 10.0), phase: self.range(0.0, TAU), spin: self.range(3.0, 6.0), ..blank() };
                    self.parts.push(p);
                }
            }
            Theme::Easter => for _ in 0..count([28, 60, 110]) { let p = self.confetti(rect, true); self.parts.push(p); },
            Theme::Spring => for _ in 0..count([24, 55, 100]) { let p = self.petal(rect, true); self.parts.push(p); },
            Theme::Summer => for _ in 0..count([36, 75, 130]) { let p = self.mote(rect, true); self.parts.push(p); },
            Theme::Fall => {
                for i in 0..count([16, 34, 60]) {
                    let mut p = self.leaf(rect, true);
                    // A few leaves already on the ground, so the look is complete right away.
                    if i < 5 { p.rest = self.range(3.0, 14.0); p.y = rect.bottom() - p.size * 0.35; p.flip = 0.0; }
                    self.parts.push(p);
                }
            }
            Theme::Halloween => {
                for i in 0..8 {
                    let color = if i % 2 == 0 { Color32::from_rgba_unmultiplied(130, 60, 190, 120) } else { Color32::from_rgba_unmultiplied(255, 112, 30, 75) };
                    let dir = if self.rnd() < 0.5 { -1.0 } else { 1.0 };
                    let p = Part { kind: 1, x: rect.left() + rect.width() * (i as f32 + 0.5) / 8.0, y: rect.bottom() + self.range(-15.0, 15.0), vx: dir * self.range(5.0, 12.0), size: self.range(120.0, 210.0), phase: self.range(0.0, TAU), color, ..blank() };
                    self.parts.push(p);
                }
                for _ in 0..count([3, 5, 8]) { let p = self.bat(rect, true); self.parts.push(p); }
            }
            Theme::Winter => {}
        }
    }

    // ---------- spawners (anywhere: on screen at start, else just outside the edge they come from) ----------

    fn snowflake(&mut self, rect: Rect, anywhere: bool) -> Part {
        Part { x: self.range(rect.left(), rect.right()), y: if anywhere { self.range(rect.top(), rect.bottom()) } else { rect.top() - 6.0 }, vy: self.range(18.0, 40.0), size: self.range(1.0, 2.6), phase: self.range(0.0, TAU), color: Color32::from_white_alpha(170), ..blank() }
    }

    fn confetti(&mut self, rect: Rect, anywhere: bool) -> Part {
        let color = PASTELS[(self.rnd() * PASTELS.len() as f32) as usize % PASTELS.len()];
        Part {
            kind: (self.rnd() < 0.45) as u8,
            x: self.range(rect.left(), rect.right()), y: if anywhere { self.range(rect.top(), rect.bottom()) } else { rect.top() - 8.0 },
            vy: self.range(14.0, 30.0), rot: self.range(0.0, TAU), spin: self.range(-2.5, 2.5), flip: self.range(0.0, TAU), flip_speed: self.range(2.0, 5.0),
            size: self.range(3.2, 5.0), phase: self.range(0.0, TAU), color: color.gamma_multiply(0.95), ..blank()
        }
    }

    fn petal(&mut self, rect: Rect, anywhere: bool) -> Part {
        let color = BLOSSOMS[(self.rnd() * BLOSSOMS.len() as f32) as usize % BLOSSOMS.len()];
        Part {
            x: self.range(rect.left() - 40.0, rect.right()), y: if anywhere { self.range(rect.top(), rect.bottom()) } else { rect.top() - 10.0 },
            vy: self.range(16.0, 34.0), rot: self.range(0.0, TAU), spin: self.range(-1.6, 1.6), flip: self.range(0.0, TAU), flip_speed: self.range(1.2, 3.2),
            size: self.range(4.0, 7.0), phase: self.range(0.0, TAU), color: color.gamma_multiply(0.92), ..blank()
        }
    }

    fn mote(&mut self, rect: Rect, anywhere: bool) -> Part {
        let roll = self.rnd();
        let kind = if roll < 0.55 { 0 } else if roll < 0.8 { 1 } else { 2 };
        Part {
            kind, x: self.range(rect.left(), rect.right()), y: if anywhere { self.range(rect.top(), rect.bottom()) } else { rect.bottom() + 6.0 },
            vx: self.range(-6.0, 6.0), vy: -self.range(5.0, 14.0), size: match kind { 0 => self.range(1.0, 2.0), 1 => self.range(1.8, 2.8), _ => self.range(3.0, 6.0) },
            phase: self.range(0.0, TAU), spin: self.range(0.25, 0.6), ..blank()
        }
    }

    fn leaf(&mut self, rect: Rect, anywhere: bool) -> Part {
        let color = LEAVES[(self.rnd() * LEAVES.len() as f32) as usize % LEAVES.len()];
        Part {
            x: self.range(rect.left() - 120.0, rect.right()), y: if anywhere { self.range(rect.top(), rect.bottom() - 30.0) } else { rect.top() - 14.0 },
            vy: self.range(22.0, 40.0), rot: self.range(0.0, TAU), spin: self.range(-2.2, 2.2), flip: self.range(0.0, TAU), flip_speed: self.range(1.5, 3.5),
            size: self.range(10.0, 16.0), phase: self.range(0.0, TAU), color, ..blank()
        }
    }

    fn bat(&mut self, rect: Rect, anywhere: bool) -> Part {
        let dir = if self.rnd() < 0.5 { -1.0 } else { 1.0 };
        let x = if anywhere { self.range(rect.left(), rect.right()) } else if dir > 0.0 { rect.left() - self.range(30.0, 260.0) } else { rect.right() + self.range(30.0, 260.0) };
        Part {
            kind: 0, x, y: self.range(rect.top() + 40.0, rect.top() + rect.height() * 0.55), vx: dir * self.range(40.0, 80.0),
            size: self.range(13.0, 21.0), phase: self.range(0.0, TAU), spin: self.range(9.0, 13.0), color: Color32::from_rgba_unmultiplied(22, 12, 28, 235), ..blank()
        }
    }

    // ---------- themes ----------

    fn christmas(&mut self, painter: &egui::Painter, mesh: &mut Mesh, rect: Rect, dt: f32, still: bool, exclude: &[Rect]) {
        let t = self.time;
        glow(mesh, rect.left_top(), rect.width() * 0.6, Color32::from_rgba_unmultiplied(40, 170, 80, 60));
        glow(mesh, rect.right_bottom(), rect.width() * 0.6, Color32::from_rgba_unmultiplied(210, 40, 50, 60));
        for i in 0..self.parts.len() {
            let mut p = self.parts[i];
            if p.kind == 0 {
                p.y += p.vy * dt;
                p.x += ((t * 0.8 + p.phase).sin() * 12.0 + 4.0) * dt;
                if p.y > rect.bottom() + 4.0 || p.x > rect.right() + 6.0 { p = self.snowflake(rect, false); }
                if !hidden(exclude, p.x, p.y) { disc(mesh, pos2(p.x, p.y), p.size, p.color); }
            } else if !hidden(exclude, p.x, p.y) {
                // A faint star that flares now and then.
                let flare = if still { 0.5 } else { (t * TAU / p.spin + p.phase).sin().max(0.0).powi(4) };
                let c = pos2(p.x, p.y);
                glow(mesh, c, p.size * 5.0, Color32::from_rgba_unmultiplied(255, 210, 110, (130.0 * flare) as u8));
                let size = p.size * (0.7 + 0.4 * flare);
                polygon(mesh, c, &shapes().star5, size, size, t * 0.2 + p.phase, Color32::from_rgb(255, 216, 112).gamma_multiply(0.3 + 0.7 * flare));
            }
            self.parts[i] = p;
        }
        garland(painter, mesh, rect, t, still, &CHRISTMAS);
    }

    fn easter(&mut self, mesh: &mut Mesh, rect: Rect, dt: f32, still: bool, exclude: &[Rect]) {
        let t = self.time;
        glow(mesh, pos2(rect.left() + rect.width() * 0.3, rect.top()), rect.width() * 0.7, Color32::from_rgba_unmultiplied(200, 170, 255, 36));
        band(mesh, Rect::from_min_max(pos2(rect.left(), rect.bottom() - 70.0), rect.max), Color32::TRANSPARENT, Color32::from_rgba_unmultiplied(150, 220, 160, 50));
        for i in 0..self.parts.len() {
            let mut p = self.parts[i];
            p.y += p.vy * dt;
            p.x += (t * 1.1 + p.phase).sin() * 18.0 * dt;
            p.rot += p.spin * dt;
            p.flip += p.flip_speed * dt;
            if p.y > rect.bottom() + 6.0 { p = self.confetti(rect, false); }
            if !hidden(exclude, p.x, p.y) {
                let squash = p.flip.cos();
                if p.kind == 0 { polygon(mesh, pos2(p.x, p.y), &shapes().square, p.size * squash, p.size * 0.5, p.rot, p.color); }
                else { polygon(mesh, pos2(p.x, p.y), &shapes().circle, p.size * squash, p.size * 0.62, p.rot, p.color); }
            }
            self.parts[i] = p;
        }
        // A few decorated eggs bobbing on the ground, in the free space between the title and the button.
        let mut spots = Vec::new();
        let mut x = rect.left() + 40.0;
        while x < rect.right() - 40.0 {
            let around = Rect::from_center_size(pos2(x, rect.bottom() - 30.0), vec2(44.0, 56.0));
            if !exclude.iter().any(|r| r.intersects(around)) { spots.push(x); }
            x += 72.0;
        }
        let chosen: Vec<f32> = if spots.len() <= 5 { spots } else { (0..5).map(|i| spots[(i * (spots.len() - 1) + 2) / 4]).collect() };
        for (i, x) in chosen.into_iter().enumerate() {
            let fi = i as f32;
            let bob = if still { 0.5 } else { 0.5 + 0.5 * (t * 1.4 + fi * 1.3).sin() };
            let tilt = if still { if i % 2 == 0 { 0.08 } else { -0.08 } } else { (t * 0.9 + fi * 2.1).sin() * 0.13 };
            let c = pos2(x, rect.bottom() - 28.0 - bob * 7.0);
            polygon(mesh, pos2(x, rect.bottom() - 7.0), &shapes().circle, 13.0 - bob * 3.0, 3.0, 0.0, Color32::from_black_alpha(70));
            egg(mesh, c, tilt, i);
        }
    }

    fn spring(&mut self, painter: &egui::Painter, mesh: &mut Mesh, rect: Rect, dt: f32, exclude: &[Rect]) {
        let t = self.time;
        glow(mesh, rect.left_top(), rect.width() * 0.7, Color32::from_rgba_unmultiplied(255, 170, 200, 40));
        glow(mesh, pos2(rect.center().x, rect.bottom()), rect.width() * 0.5, Color32::from_rgba_unmultiplied(120, 205, 120, 30));
        // A blossoming branch in the top-left corner.
        let o = rect.left_top();
        let bark = Color32::from_rgb(74, 46, 42);
        let main = [vec2(-12.0, 66.0), vec2(70.0, 46.0), vec2(150.0, 34.0), vec2(232.0, 18.0), vec2(280.0, 16.0)];
        for (pair, width) in main.windows(2).zip([7.0, 5.5, 4.0, 2.5]) { painter.line_segment([o + pair[0], o + pair[1]], Stroke::new(width, bark)); }
        painter.line_segment([o + vec2(70.0, 46.0), o + vec2(98.0, 80.0)], Stroke::new(3.0, bark));
        painter.line_segment([o + vec2(150.0, 34.0), o + vec2(178.0, 62.0)], Stroke::new(2.2, bark));
        painter.line_segment([o + vec2(150.0, 34.0), o + vec2(168.0, 8.0)], Stroke::new(2.0, bark));
        let flowers = [(40.0, 52.0, 1.0), (72.0, 40.0, 1.1), (98.0, 80.0, 0.9), (118.0, 44.0, 1.0), (152.0, 28.0, 1.2), (178.0, 62.0, 0.9), (168.0, 8.0, 0.8), (205.0, 22.0, 1.0), (240.0, 12.0, 0.85), (276.0, 18.0, 0.7)];
        for (i, (x, y, s)) in flowers.into_iter().enumerate() {
            let c = o + vec2(x, y);
            let turn = i as f32 * 0.7;
            for k in 0..5 {
                let a = turn + k as f32 * TAU / 5.0;
                let dir = vec2(a.cos(), a.sin());
                polygon(mesh, c + dir * 4.6 * s, &shapes().petal, 4.4 * s, 4.4 * s, a + PI / 2.0, BLOSSOMS[(i + k) % 3]);
            }
            disc(mesh, c, 1.8 * s, Color32::from_rgb(255, 214, 120));
        }
        for i in 0..self.parts.len() {
            let mut p = self.parts[i];
            p.y += p.vy * dt;
            p.x += ((t * 1.3 + p.phase).sin() * 22.0 + 8.0) * dt;
            p.rot += p.spin * dt;
            p.flip += p.flip_speed * dt;
            if p.y > rect.bottom() + 8.0 || p.x > rect.right() + 10.0 { p = self.petal(rect, false); }
            if !hidden(exclude, p.x, p.y) { polygon(mesh, pos2(p.x, p.y), &shapes().petal, p.size * p.flip.cos(), p.size, p.rot, p.color); }
            self.parts[i] = p;
        }
    }

    fn summer(&mut self, mesh: &mut Mesh, rect: Rect, dt: f32, still: bool, exclude: &[Rect]) {
        let t = self.time;
        band(mesh, Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + rect.height() * 0.45)), Color32::from_rgba_unmultiplied(255, 165, 80, 36), Color32::TRANSPARENT);
        // Just outside the top-right corner (like Electron): only the glow and the rays show, never a disc behind
        // the photo credit pill.
        sun(mesh, rect, t, still, false, Color32::from_rgb(255, 226, 165), Color32::from_rgba_unmultiplied(255, 190, 100, 70), Color32::from_rgba_unmultiplied(255, 234, 180, 150), true);
        for i in 0..self.parts.len() {
            let mut p = self.parts[i];
            p.x += (p.vx + (t * p.spin * 2.0 + p.phase).sin() * 10.0) * dt;
            p.y += (p.vy + (t * p.spin * 1.3 + p.phase).cos() * 5.0) * dt;
            if p.y < rect.top() - 8.0 { p = self.mote(rect, false); }
            if p.x < rect.left() - 8.0 { p.x = rect.right() + 6.0; } else if p.x > rect.right() + 8.0 { p.x = rect.left() - 6.0; }
            if !hidden(exclude, p.x, p.y) {
                let c = pos2(p.x, p.y);
                let pulse = if still { 0.7 } else { 0.5 + 0.5 * (t * p.spin * 4.0 + p.phase).sin() };
                match p.kind {
                    0 => disc(mesh, c, p.size, Color32::from_rgba_unmultiplied(255, 240, 200, (90.0 + 80.0 * pulse) as u8)),
                    1 => {
                        glow(mesh, c, 10.0, Color32::from_rgba_unmultiplied(225, 255, 120, (120.0 * pulse) as u8));
                        disc(mesh, c, p.size * 0.7, Color32::from_rgba_unmultiplied(250, 255, 205, (150.0 + 100.0 * pulse) as u8));
                    }
                    _ => {
                        let flare = pulse.powi(3);
                        polygon(mesh, c, &shapes().star4, p.size * (0.5 + 0.5 * flare), p.size * (0.5 + 0.5 * flare), 0.0, Color32::from_rgba_unmultiplied(255, 248, 220, (60.0 + 190.0 * flare) as u8));
                    }
                }
            }
            self.parts[i] = p;
        }
    }

    fn fall(&mut self, mesh: &mut Mesh, rect: Rect, dt: f32, exclude: &[Rect]) {
        let t = self.time;
        glow(mesh, pos2(rect.center().x, rect.bottom()), rect.width() * 0.7, Color32::from_rgba_unmultiplied(230, 110, 40, 42));
        glow(mesh, rect.right_top(), rect.width() * 0.5, Color32::from_rgba_unmultiplied(255, 170, 80, 26));
        // Wind gusts every 7 to 13 s.
        if t > self.next_gust { self.gust_until = t + 2.5; self.next_gust = t + self.range(7.0, 13.0); }
        let gust = if t < self.gust_until { 2.2 * (PI * (self.gust_until - t) / 2.5).sin() } else { 0.0 };
        self.wind += (0.25 + gust - self.wind) * (1.0 - (-1.5 * dt).exp());
        let resting = self.parts.iter().filter(|p| p.rest > 0.0).count();
        let mut resting_now = resting;
        for i in 0..self.parts.len() {
            let mut p = self.parts[i];
            let mut alpha = 1.0;
            if p.rest > 0.0 {
                p.rest -= dt;
                if self.wind > 1.4 { p.x += (self.wind - 1.4) * 14.0 * dt; }
                alpha = (p.rest / 1.5).min(1.0);
                if p.rest <= 0.0 { p = self.leaf(rect, false); resting_now -= 1; }
            } else {
                p.y += p.vy * dt;
                p.x += (self.wind * 55.0 + (t * 1.2 + p.phase).sin() * 20.0) * dt;
                p.rot += p.spin * dt * (1.0 + self.wind * 0.5);
                p.flip += p.flip_speed * dt;
                if p.y >= rect.bottom() - p.size * 0.4 {
                    if resting_now < 12 && self.rnd() < 0.7 {
                        p.rest = self.range(8.0, 16.0);
                        p.y = rect.bottom() - p.size * 0.35;
                        p.flip = 0.0;
                        resting_now += 1;
                    } else { p = self.leaf(rect, false); }
                }
                if p.x > rect.right() + 20.0 { p.x = rect.left() - 20.0; }
            }
            if !hidden(exclude, p.x, p.y) {
                let color = p.color.gamma_multiply(alpha);
                let squash = p.flip.cos();
                polygon(mesh, pos2(p.x, p.y), &shapes().leaf, p.size * squash, p.size, p.rot, color);
                let stem = vec2(-p.rot.sin(), p.rot.cos()) * p.size * 0.48;
                polygon(mesh, pos2(p.x, p.y) + stem, &shapes().square, p.size * 0.05 * squash.abs().max(0.3), p.size * 0.2, p.rot, color);
            }
            self.parts[i] = p;
        }
    }

    fn halloween(&mut self, mesh: &mut Mesh, rect: Rect, dt: f32, still: bool, exclude: &[Rect]) {
        let t = self.time;
        if !still && t > self.next_flicker { self.flicker_until = t + 0.45; self.next_flicker = t + self.range(7.0, 14.0); }
        let light = if t < self.flicker_until { 0.5 + 0.5 * (t * 42.0).sin().abs() } else { 1.0 };
        glow(mesh, rect.right_top(), rect.width() * 0.7, Color32::from_rgba_unmultiplied(110, 40, 165, 70));
        glow(mesh, rect.left_bottom(), rect.width() * 0.6, Color32::from_rgba_unmultiplied(230, 100, 20, 40));
        moon(mesh, rect, light);
        for i in 0..self.parts.len() {
            let mut p = self.parts[i];
            p.x += p.vx * dt;
            if p.kind == 1 {
                // Fog: big soft blobs drifting along the bottom.
                if p.x < rect.left() - p.size { p.x = rect.right() + p.size; } else if p.x > rect.right() + p.size { p.x = rect.left() - p.size; }
                let breathe = (t * 0.3 + p.phase).sin();
                glow(mesh, pos2(p.x, p.y + breathe * 8.0), p.size * (1.0 + 0.08 * breathe), p.color);
            } else {
                if (p.vx > 0.0 && p.x > rect.right() + 30.0) || (p.vx < 0.0 && p.x < rect.left() - 30.0) { p = self.bat(rect, false); }
                let y = p.y + (t * 1.1 + p.phase).sin() * 14.0;
                if !hidden(exclude, p.x, y) {
                    let flap = if still { 0.3 } else { (t * p.spin + p.phase).sin() };
                    // A faint moonlit rim behind the dark silhouette, so bats read on a dark sky or photo.
                    bat(mesh, pos2(p.x, y - 0.6), p.size * 1.1, flap, Color32::from_rgba_unmultiplied(170, 120, 235, 120));
                    bat(mesh, pos2(p.x, y), p.size, flap, p.color);
                }
            }
            self.parts[i] = p;
        }
        if light < 1.0 {
            let dim = Color32::from_rgba_unmultiplied(12, 4, 20, ((1.0 - light) * 70.0) as u8);
            band(mesh, rect, dim, dim);
        }
    }
}

fn blank() -> Part {
    Part { x: 0.0, y: 0.0, vx: 0.0, vy: 0.0, rot: 0.0, spin: 0.0, flip: 0.0, flip_speed: 0.0, size: 1.0, phase: 0.0, color: Color32::WHITE, kind: 0, rest: 0.0 }
}

pub(super) fn hidden(exclude: &[Rect], x: f32, y: f32) -> bool {
    exclude.iter().any(|r| r.contains(pos2(x, y)))
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    super::super::theme::lerp_color(a, b, t)
}

// ---------- unit shapes, built once ----------

pub(super) struct Shapes { pub(super) circle: Vec<Vec2>, pub(super) round: Vec<Vec2>, pub(super) square: Vec<Vec2>, pub(super) petal: Vec<Vec2>, pub(super) leaf: Vec<Vec2>, pub(super) star4: Vec<Vec2>, pub(super) star5: Vec<Vec2>, egg: Vec<Vec2> }

pub(super) fn shapes() -> &'static Shapes {
    static SHAPES: OnceLock<Shapes> = OnceLock::new();
    SHAPES.get_or_init(|| {
        let ring = |n: usize, f: &dyn Fn(f32) -> Vec2| (0..n).map(|i| f(i as f32 / n as f32 * TAU)).collect::<Vec<_>>();
        let star = |points: usize, inner: f32| ring(points * 2, &|a| { let r = if ((a / TAU * (points * 2) as f32).round() as usize).is_multiple_of(2) { 1.0 } else { inner }; vec2((a - PI / 2.0).cos(), (a - PI / 2.0).sin()) * r });
        Shapes {
            circle: ring(14, &|a| vec2(a.cos(), a.sin())),
            square: vec![vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0)],
            // Cherry-blossom petal: an oval with a small notch at its tip.
            petal: ring(18, &|a| {
                let tip = (-((a - 1.5 * PI) / 0.28).powi(2)).exp();
                vec2(a.cos() * 0.6, a.sin() * (1.0 - 0.35 * tip))
            }),
            // Maple leaf, tip up: right half by angle around the centre, then mirrored (star-shaped for the fan).
            leaf: {
                let right = [(0.0, -1.0), (0.12, -0.68), (0.3, -0.76), (0.24, -0.42), (0.6, -0.62), (0.54, -0.4), (0.95, -0.4), (0.76, -0.18), (0.86, -0.04), (0.46, 0.1), (0.5, 0.32), (0.12, 0.24), (0.04, 0.3)];
                let mut points: Vec<Vec2> = right.iter().map(|&(x, y)| vec2(x, y)).collect();
                points.push(vec2(0.0, 0.3));
                points.extend(right.iter().rev().filter(|p| p.0 > 0.0).map(|&(x, y)| vec2(-x, y)));
                points
            },
            round: ring(40, &|a| vec2(a.cos(), a.sin())),
            star4: star(4, 0.28),
            star5: star(5, 0.45),
            egg: ring(24, &|a| vec2(0.78 * a.cos() * (1.0 + 0.12 * a.sin()), a.sin())),
        }
    })
}

// ---------- mesh helpers (fans with a 1 px transparent rim, a cheap anti-aliasing) ----------

/// `points` (unit shape around 0,0) scaled by sx, sy, rotated by rot, around `c`.
pub(super) fn polygon(mesh: &mut Mesh, c: Pos2, points: &[Vec2], sx: f32, sy: f32, rot: f32, color: Color32) {
    let (sin, cos) = rot.sin_cos();
    let base = mesh.vertices.len() as u32;
    let n = points.len() as u32;
    mesh.colored_vertex(c, color);
    for p in points {
        let local = vec2(p.x * sx, p.y * sy);
        let offset = vec2(local.x * cos - local.y * sin, local.x * sin + local.y * cos);
        let outward = offset.normalized() * 0.8;
        mesh.colored_vertex(c + offset, color);
        mesh.colored_vertex(c + offset + outward, Color32::TRANSPARENT);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let (a, a_rim, b, b_rim) = (base + 1 + 2 * i, base + 2 + 2 * i, base + 1 + 2 * j, base + 2 + 2 * j);
        mesh.add_triangle(base, a, b);
        mesh.add_triangle(a, a_rim, b_rim);
        mesh.add_triangle(a, b_rim, b);
    }
}

pub(super) fn disc(mesh: &mut Mesh, c: Pos2, r: f32, color: Color32) {
    polygon(mesh, c, &shapes().circle, r, r, 0.0, color);
}

/// Radial glow: `color` at the centre fading to nothing at `r`.
pub(super) fn glow(mesh: &mut Mesh, c: Pos2, r: f32, color: Color32) {
    if color == Color32::TRANSPARENT { return; }
    let base = mesh.vertices.len() as u32;
    mesh.colored_vertex(c, color);
    const N: u32 = 28;
    for i in 0..N {
        let a = i as f32 / N as f32 * TAU;
        let dir = vec2(a.cos(), a.sin());
        mesh.colored_vertex(c + dir * r * 0.45, color.gamma_multiply(0.4));
        mesh.colored_vertex(c + dir * r, Color32::TRANSPARENT);
    }
    for i in 0..N {
        let j = (i + 1) % N;
        let (a, a_out, b, b_out) = (base + 1 + 2 * i, base + 2 + 2 * i, base + 1 + 2 * j, base + 2 + 2 * j);
        mesh.add_triangle(base, a, b);
        mesh.add_triangle(a, a_out, b_out);
        mesh.add_triangle(a, b_out, b);
    }
}

/// Vertical gradient over `rect`.
pub(super) fn band(mesh: &mut Mesh, rect: Rect, top: Color32, bottom: Color32) {
    let base = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(base, base + 1, base + 2);
    mesh.add_triangle(base, base + 2, base + 3);
}

/// A decorated egg (half size 14.5 x 19): pastel shell, zigzag band, dots and a highlight.
fn egg(mesh: &mut Mesh, c: Pos2, tilt: f32, index: usize) {
    egg_with(mesh, c, tilt, 1.0, &PASTELS, index, 1.0);
}

/// An egg `scale` times the Easter size, shell/band/dots taken from `palette` (not empty) around `index`.
pub(super) fn egg_with(mesh: &mut Mesh, c: Pos2, tilt: f32, scale: f32, palette: &[Color32], index: usize, opacity: f32) {
    let (w, h) = (14.5 * scale, 19.0 * scale);
    let pick = |k: usize| palette[(index + k) % palette.len()];
    let shell = pick(0).gamma_multiply(opacity);
    let stripe = pick(2);
    // A shade darker than the pastel so the band reads on any shell.
    let stripe = Color32::from_rgb(stripe.r().saturating_sub(40), stripe.g().saturating_sub(30), stripe.b().saturating_sub(10)).gamma_multiply(opacity);
    let dots = pick(4).gamma_multiply(opacity);
    let (sin, cos) = tilt.sin_cos();
    let at = |u: f32, v: f32| { let l = vec2(u * w, v * h); c + vec2(l.x * cos - l.y * sin, l.x * sin + l.y * cos) };
    polygon(mesh, c, &shapes().egg, w, h, tilt, shell);
    // Zigzag band across the middle, following the shell's width.
    let half_width = |v: f32| 0.78 * (1.0 - v * v).max(0.0).sqrt() * (1.0 + 0.12 * v) * 0.97;
    const N: usize = 10;
    let base = mesh.vertices.len() as u32;
    for k in 0..=N {
        let zig = if k % 2 == 0 { -0.07 } else { 0.07 };
        let (top, bottom) = (-0.1 + zig, 0.2 - zig);
        let u = -1.0 + 2.0 * k as f32 / N as f32;
        mesh.colored_vertex(at(u * half_width(top), top), stripe);
        mesh.colored_vertex(at(u * half_width(bottom), bottom), stripe);
    }
    for k in 0..N as u32 {
        let (a, b, c2, d) = (base + 2 * k, base + 2 * k + 1, base + 2 * k + 2, base + 2 * k + 3);
        mesh.add_triangle(a, b, d);
        mesh.add_triangle(a, d, c2);
    }
    for u in [-0.4, 0.0, 0.4] { disc(mesh, at(u * half_width(-0.5), -0.5), 2.0 * scale, dots); }
    for u in [-0.3, 0.3] { disc(mesh, at(u * half_width(0.55), 0.55), 1.8 * scale, dots); }
    polygon(mesh, at(-0.32, -0.45), &shapes().circle, 2.2 * scale, 4.0 * scale, tilt + 0.4, Color32::from_white_alpha(90).gamma_multiply(opacity));
}

/// A bat seen from the front; `flap` in -1..1 moves the wing tips.
pub(super) fn bat(mesh: &mut Mesh, c: Pos2, s: f32, flap: f32, color: Color32) {
    polygon(mesh, c + vec2(0.0, 0.05 * s), &shapes().circle, 0.3 * s, 0.45 * s, 0.0, color);
    disc(mesh, c - vec2(0.0, 0.38 * s), 0.22 * s, color);
    for side in [-1.0_f32, 1.0] {
        let p = |x: f32, y: f32| c + vec2(side * x * s, y * s);
        let base = mesh.vertices.len() as u32;
        // Ear, then the wing as a fan from the shoulder (scalloped trailing edge).
        for v in [p(0.06, -0.5), p(0.14, -0.78), p(0.2, -0.45)] { mesh.colored_vertex(v, color); }
        mesh.add_triangle(base, base + 1, base + 2);
        let f = flap;
        let wing = [p(0.15, -0.15), p(0.55, -0.45 - 0.35 * f), p(1.15, -0.3 - 0.6 * f), p(0.95, 0.1 - 0.35 * f), p(0.78, -0.02 - 0.25 * f), p(0.6, 0.2 - 0.2 * f), p(0.42, 0.06 - 0.1 * f), p(0.2, 0.2)];
        let start = mesh.vertices.len() as u32;
        for v in wing { mesh.colored_vertex(v, color); }
        for k in 1..wing.len() as u32 - 1 { mesh.add_triangle(start, start + k, start + k + 1); }
    }
}

/// Garland of bulbs hanging from hooks along the top edge, blinking slowly (`colors` must not be empty).
#[inline(never)] // see draw() in custom.rs: keeps LLVM within its stack on Windows
pub(super) fn garland(painter: &egui::Painter, mesh: &mut Mesh, rect: Rect, t: f32, still: bool, colors: &[Color32]) {
    let hooks = (rect.width() / 200.0).round().max(3.0) as usize;
    let spacing = rect.width() / hooks as f32;
    let sag = 16.0;
    let top = rect.top() + 1.0;
    let mut wire = Vec::with_capacity(hooks * 12 + 1);
    let mut bulb = 0usize;
    for k in 0..hooks {
        let x0 = rect.left() + k as f32 * spacing;
        let point = |u: f32| pos2(x0 + u * spacing, top + 4.0 * sag * u * (1.0 - u));
        for j in 0..12 { wire.push(point(j as f32 / 12.0)); }
        let per = (spacing / 34.0).round().max(2.0) as usize;
        for j in 0..per {
            let u = (j as f32 + 0.5) / per as f32;
            let c = point(u) + vec2(0.0, 5.5);
            let color = colors[bulb % colors.len()];
            let level = if still { 0.85 } else { 0.35 + 0.65 * (0.5 + 0.5 * (t * 1.6 + bulb as f32 * 2.39).sin()).powi(2) };
            glow(mesh, c, 14.0, color.gamma_multiply(0.45 * level));
            polygon(mesh, c, &shapes().circle, 3.4, 4.8, 0.0, lerp(color.gamma_multiply(0.35), color, level));
            disc(mesh, c - vec2(0.0, 4.6), 1.6, Color32::from_rgb(70, 82, 70));
            bulb += 1;
        }
    }
    wire.push(pos2(rect.right(), top));
    painter.add(egui::Shape::line(wire, Stroke::new(1.6, Color32::from_rgb(26, 64, 38))));
}

/// A sun just outside a top corner: slow light rays toward the opposite bottom corner (optional) and two glows.
#[allow(clippy::too_many_arguments)]
#[inline(never)] // see draw() in custom.rs: keeps LLVM within its stack on Windows
pub(super) fn sun(mesh: &mut Mesh, rect: Rect, t: f32, still: bool, left: bool, ray: Color32, outer: Color32, inner: Color32, rays: bool) {
    let sun = if left { pos2(rect.left() - 10.0, rect.top() - 10.0) } else { pos2(rect.right() + 10.0, rect.top() - 10.0) };
    let length = rect.width().max(rect.height()) * 1.25;
    for i in 0..if rays { 7 } else { 0 } {
        let fi = i as f32;
        let sway = if still { 0.0 } else { (t * 0.15 + fi).sin() * 0.04 };
        let angle = (95.0 + fi * 15.0_f32).to_radians() + sway;
        let angle = if left { PI - angle } else { angle };
        let pulse = if still { 0.8 } else { 0.6 + 0.4 * (t * 0.5 + fi * 1.7).sin() };
        let dir = vec2(angle.cos(), angle.sin());
        let side = vec2(-dir.y, dir.x) * length * (0.05 + 0.015 * (fi * 1.9).sin());
        // Bright along the middle, fading to nothing at both edges and toward the end.
        let color = Color32::from_rgba_unmultiplied(ray.r(), ray.g(), ray.b(), (26.0 * pulse) as u8);
        let (near, far) = (sun + dir * 24.0, sun + dir * length);
        let base = mesh.vertices.len() as u32;
        for (v, c) in [(near - side * 0.04, Color32::TRANSPARENT), (near, color), (near + side * 0.04, Color32::TRANSPARENT), (far - side, Color32::TRANSPARENT), (far, color.gamma_multiply(0.1)), (far + side, Color32::TRANSPARENT)] {
            mesh.colored_vertex(v, c);
        }
        for (a, b, c) in [(0, 1, 4), (0, 4, 3), (1, 2, 5), (1, 5, 4)] { mesh.add_triangle(base + a, base + b, base + c); }
    }
    glow(mesh, sun, 300.0, outer);
    glow(mesh, sun, 130.0, inner);
}

/// The full moon of Halloween near the top-left corner; `light` < 1 dims it (flicker).
#[inline(never)] // see draw() in custom.rs: keeps LLVM within its stack on Windows
pub(super) fn moon(mesh: &mut Mesh, rect: Rect, light: f32) {
    let moon = pos2(rect.left() + 120.0, rect.top() + 92.0);
    glow(mesh, moon, 170.0, Color32::from_rgba_unmultiplied(255, 228, 170, (55.0 * light) as u8));
    glow(mesh, moon, 70.0, Color32::from_rgba_unmultiplied(255, 240, 200, (95.0 * light) as u8));
    polygon(mesh, moon, &shapes().round, 30.0, 30.0, 0.0, Color32::from_rgb(250, 240, 205).gamma_multiply(0.75 + 0.25 * light));
    for (offset, r) in [(vec2(-8.0, -6.0), 6.0), (vec2(9.0, 5.0), 4.5), (vec2(-2.0, 12.0), 3.5), (vec2(12.0, -10.0), 2.5)] {
        disc(mesh, moon + offset, r, Color32::from_rgb(222, 207, 168).gamma_multiply(0.75 + 0.25 * light));
    }
}
