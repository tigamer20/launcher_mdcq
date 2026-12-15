//! Winter theme drawn over the whole window: snow with cursor physics, pile, aurora, gold flakes.
use super::super::{rand_unit, save_setting, LauncherApp};
use eframe::egui;
use std::time::Duration;

#[derive(Clone, Copy)]
pub(in crate::app) struct Flake { x: f32, y: f32, vx: f32, vy: f32, radius: f32, phase: f32, gold: bool }

#[derive(Default)]
pub(in crate::app) struct SnowField { flakes: Vec<Flake>, pile: Vec<f32>, rng: u32, pub(super) last: Option<f64>, size: egui::Vec2 }

impl LauncherApp {
    /// `speed` < 1 slows everything down (reduced motion); flakes inside `exclude` are not drawn.
    // Kept out of draw_theme: inlining the three renderers into one function made LLVM overflow its stack when
    // compiling for Windows (release build), so each renderer stays a separate function.
    #[inline(never)]
    pub(super) fn draw_winter(&mut self, ctx: &egui::Context, painter: &egui::Painter, speed: f32, exclude: &[egui::Rect]) {
        // Every effect is on: the per-effect toggles left Paramètres with themes v2 (only « Effets visuels » stays).
        let enabled = |_: &str| true;
        let rect = painter.clip_rect();
        let now = ctx.input(|i| i.time);
        let dt = self.snow.last.replace(now).map_or(1.0 / 60.0, |last| (now - last).clamp(0.0, 0.05)) as f32 * speed;
        let gold = enabled("gold");
        let snow_on = enabled("snow");
        let cell = 4.0;
        let columns = (rect.width() / cell).ceil().max(1.0) as usize;
        if self.snow.size != rect.size() {
            self.snow.size = rect.size();
            self.snow.pile.resize(columns, 0.0);
            if self.snow.rng == 0 { self.snow.rng = 0x91e1_0da5; }
        }
        let target = if snow_on { 200 } else { 0 };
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
        ctx.request_repaint_after(Duration::from_millis(if speed < 1.0 { 50 } else { 16 }));
        let time = now as f32;
        if enabled("aurora") { aurora(painter, rect, time, &[egui::Color32::from_rgb(45, 220, 160)], 12); }
        if enabled("pile") && self.snow.pile.iter().any(|height| *height > 0.1) {
            let mut points = Vec::with_capacity(self.snow.pile.len() + 2); points.push(egui::pos2(rect.left(), rect.bottom()));
            for (i, height) in self.snow.pile.iter().enumerate() { points.push(egui::pos2(rect.left() + i as f32 * cell, rect.bottom() - height)); }
            points.push(egui::pos2(rect.right(), rect.bottom()));
            painter.add(egui::Shape::convex_polygon(points, egui::Color32::from_rgb(220, 235, 248), egui::Stroke::NONE));
        }
        for flake in &self.snow.flakes {
            if exclude.iter().any(|r| r.contains(egui::pos2(flake.x, flake.y))) { continue; }
            if flake.gold { let color = egui::Color32::from_rgb(255, 179, 92); painter.circle_filled(egui::pos2(flake.x, flake.y), 4.0 + (time * 4.0).sin().abs(), color); }
            else { painter.circle_filled(egui::pos2(flake.x, flake.y), flake.radius, egui::Color32::from_white_alpha(160)); }
        }
        if enabled("frost") { if let Some(mouse) = pointer { painter.circle_stroke(mouse, 26.0, egui::Stroke::new(1.5, egui::Color32::from_rgba_unmultiplied(190, 230, 255, 90))); } }
    }

}

/// Four slow wavy bands across the top (colours cycle through `colors`, not empty), `alpha` 0..255.
#[inline(never)] // see draw() in custom.rs: keeps LLVM within its stack on Windows
pub(super) fn aurora(painter: &egui::Painter, rect: egui::Rect, time: f32, colors: &[egui::Color32], alpha: u8) {
    for band in 0..4 {
        let points = (0..=32).map(|i| { let x = rect.left() + rect.width() * i as f32 / 32.0; let y = rect.top() + 80.0 + band as f32 * 17.0 + (x * 0.008 + time * 0.25 + band as f32).sin() * 24.0; egui::pos2(x, y) }).collect();
        let c = colors[band % colors.len()];
        painter.add(egui::Shape::line(points, egui::Stroke::new(14.0, egui::Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha))));
    }
}
