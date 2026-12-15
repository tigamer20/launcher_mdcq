//! Special themes drawn on a never-clickable layer under the page content (crate::themes picks the theme).
//! Winter keeps its own physics (winter.rs); the other six share the light particle field of seasonal.rs.
pub(super) mod seasonal;
pub(super) mod winter;

use super::LauncherApp;
use crate::themes::Theme;
use eframe::egui;
use std::time::Instant;

impl LauncherApp {
    /// The theme shown now: the admin's `pack.themes` (defaults while no manifest arrived) and the player's choice.
    pub(super) fn active_theme(&self) -> Option<Theme> {
        if let Some(forced) = forced_theme() { return forced; }
        let enabled = self.state.manifest.as_ref().map(|p| p.themes).unwrap_or_default();
        crate::themes::active(&enabled, &self.settings)
    }

    /// Particle density 0..=2 (Légère / Normale / Tempête), shared by every theme.
    pub(super) fn theme_amount(&self) -> usize {
        self.settings.get("winter").and_then(|v| v.get("amount")).and_then(serde_json::Value::as_u64).unwrap_or(1).min(2) as usize
    }

    /// Draws the active theme. Nothing moves while the game runs (the window is hidden or minimized anyway).
    pub(super) fn draw_theme(&mut self, ctx: &egui::Context, painter: &egui::Painter, exclude: &[egui::Rect]) {
        if self.in_game { self.fx.reset(); self.snow.last = None; return; }
        let Some(theme) = self.active_theme() else { return };
        let started = Instant::now();
        let speed = if reduced_motion() { 0.2 } else { 1.0 };
        if theme == Theme::Winter {
            self.draw_winter(ctx, painter, speed, exclude);
        } else {
            let amount = self.theme_amount();
            self.fx.draw(ctx, painter, theme, amount, speed, exclude);
        }
        if perf_enabled() { self.fx.perf.add(theme, started.elapsed().as_secs_f64() * 1000.0); }
    }
}

/// Accent colour of a theme (home kicker); None keeps the launcher's own colour.
pub(super) fn accent(theme: Option<Theme>) -> Option<egui::Color32> {
    Some(match theme? {
        Theme::Winter => return None,
        Theme::Christmas => egui::Color32::from_rgb(255, 128, 118),
        Theme::Easter => egui::Color32::from_rgb(214, 190, 255),
        Theme::Spring => egui::Color32::from_rgb(255, 182, 206),
        Theme::Summer => egui::Color32::from_rgb(255, 204, 112),
        Theme::Fall => egui::Color32::from_rgb(255, 156, 82),
        Theme::Halloween => egui::Color32::from_rgb(255, 140, 50),
    })
}

/// Dev only: ATM_THEME=<key>|none forces a theme whatever the pack and the settings say (screenshots).
fn forced_theme() -> Option<Option<Theme>> {
    static FORCED: std::sync::OnceLock<Option<Option<Theme>>> = std::sync::OnceLock::new();
    *FORCED.get_or_init(|| {
        let key = std::env::var("ATM_THEME").ok()?;
        if key == "none" { Some(None) } else { Theme::from_key(key.trim()).map(Some) }
    })
}

fn perf_enabled() -> bool {
    static PERF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PERF.get_or_init(|| std::env::var("ATM_THEME_PERF").is_ok_and(|v| v == "1"))
}

/// The system asks for less motion: themes then move very slowly and stop blinking.
/// Windows: "Afficher les animations" off; Linux: GNOME `enable-animations` false. ATM_REDUCED_MOTION=1 forces it.
/// Asked once on a thread at startup (gsettings can be slow); "no preference" until it answers.
pub(super) fn reduced_motion() -> bool {
    REDUCED.get().copied().unwrap_or(false)
}

static REDUCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

pub(super) fn detect_reduced_motion() {
    std::thread::spawn(|| {
        let reduced = match std::env::var("ATM_REDUCED_MOTION") { Ok(value) => value == "1", Err(_) => system_reduced_motion() };
        let _ = REDUCED.set(reduced);
    });
}

#[cfg(windows)]
fn system_reduced_motion() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};
    let mut animations: i32 = 1;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL into the pointed value.
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut animations as *mut i32).cast(), 0) };
    ok != 0 && animations == 0
}

#[cfg(not(windows))]
fn system_reduced_motion() -> bool {
    // A missing gsettings means "no preference".
    std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .is_some_and(|out| out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "false")
}

/// Frame cost of the theme layer for ATM_THEME_PERF=1 (printed to stderr every 120 frames).
#[derive(Default)]
pub(super) struct Perf { frames: u32, total: f64, max: f64 }

impl Perf {
    fn add(&mut self, theme: Theme, ms: f64) {
        self.frames += 1;
        self.total += ms;
        self.max = self.max.max(ms);
        if self.frames >= 120 {
            eprintln!("theme perf ({}): {} frames, avg {:.3} ms, max {:.3} ms", theme.key(), self.frames, self.total / self.frames as f64, self.max);
            *self = Perf::default();
        }
    }
}
