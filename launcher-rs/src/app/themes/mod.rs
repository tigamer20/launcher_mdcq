//! Special themes drawn on a never-clickable layer under the page content (crate::themes picks the theme).
//! Winter keeps its own physics (winter.rs); the other six built-ins share the light particle field of seasonal.rs;
//! custom themes from the admin website draw their layers with the same painters (custom.rs).
pub(super) mod custom;
pub(super) mod seasonal;
pub(super) mod winter;

use super::LauncherApp;
use crate::pack::ServerManifest;
use crate::themes::{Active, Theme, Themes};
use eframe::egui;
use std::time::Instant;

/// The themes in force: the admin's `pack.themes` (defaults while no manifest arrived), or ATM_THEME_JSON (dev).
fn themes_of(manifest: &Option<ServerManifest>) -> &Themes {
    static DEFAULT: std::sync::OnceLock<Themes> = std::sync::OnceLock::new();
    if let Some(dev) = dev_themes() { return dev; }
    manifest.as_ref().map(|p| &p.themes).unwrap_or_else(|| DEFAULT.get_or_init(Themes::default))
}

/// The theme shown now; None: base look (nothing enabled, or « Effets visuels » off).
fn shown<'a>(manifest: &'a Option<ServerManifest>, settings: &serde_json::Value) -> Option<Active<'a>> {
    if let Some(forced) = forced_theme() { return forced.map(Active::Builtin); }
    themes_of(manifest).shown(settings)
}

impl LauncherApp {
    pub(super) fn active_theme(&self) -> Option<Active<'_>> {
        shown(&self.state.manifest, &self.settings)
    }

    /// Accent colour of the theme shown (home kicker, and the big button for a custom theme's `accent`).
    pub(super) fn theme_accent(&self) -> Option<egui::Color32> {
        accent(self.active_theme())
    }

    /// Draws the active theme. Nothing moves while the game runs (the window is hidden or minimized anyway).
    pub(super) fn draw_theme(&mut self, ctx: &egui::Context, painter: &egui::Painter, exclude: &[egui::Rect]) {
        if self.in_game { self.fx.reset(); self.custom_fx.reset(); self.snow.last = None; return; }
        let started = Instant::now();
        let speed = if reduced_motion() { 0.2 } else { 1.0 };
        let key = match shown(&self.state.manifest, &self.settings) {
            None => return,
            Some(Active::Custom(theme)) => {
                self.custom_fx.draw(ctx, painter, theme, speed, exclude);
                theme.id.clone()
            }
            Some(Active::Builtin(Theme::Winter)) => {
                self.draw_winter(ctx, painter, speed, exclude);
                Theme::Winter.key().to_string()
            }
            Some(Active::Builtin(theme)) => {
                self.fx.draw(ctx, painter, theme, 1, speed, exclude);
                theme.key().to_string()
            }
        };
        if perf_enabled() { self.fx.perf.add(&key, started.elapsed().as_secs_f64() * 1000.0); }
    }
}

/// Accent colour of a theme; None keeps the launcher's own colour.
fn accent(theme: Option<Active<'_>>) -> Option<egui::Color32> {
    Some(match theme? {
        Active::Custom(custom) => { let [r, g, b] = custom.accent?; egui::Color32::from_rgb(r, g, b) }
        Active::Builtin(Theme::Winter) => return None,
        Active::Builtin(Theme::Christmas) => egui::Color32::from_rgb(255, 128, 118),
        Active::Builtin(Theme::Easter) => egui::Color32::from_rgb(214, 190, 255),
        Active::Builtin(Theme::Spring) => egui::Color32::from_rgb(255, 182, 206),
        Active::Builtin(Theme::Summer) => egui::Color32::from_rgb(255, 204, 112),
        Active::Builtin(Theme::Fall) => egui::Color32::from_rgb(255, 156, 82),
        Active::Builtin(Theme::Halloween) => egui::Color32::from_rgb(255, 140, 50),
    })
}

/// Dev only: ATM_THEME=<key>|none forces a built-in theme whatever the pack and the settings say (screenshots).
fn forced_theme() -> Option<Option<Theme>> {
    static FORCED: std::sync::OnceLock<Option<Option<Theme>>> = std::sync::OnceLock::new();
    *FORCED.get_or_init(|| {
        let key = std::env::var("ATM_THEME").ok()?;
        if key == "none" { Some(None) } else { Theme::from_key(key.trim()).map(Some) }
    })
}

/// Dev only: ATM_THEME_JSON=<file> replaces `pack.themes` with that themes object (same sanitizing), to preview a
/// custom theme without a server. Images still come from the server URL (ATM_SERVER_URL) or the theme-assets cache.
fn dev_themes() -> Option<&'static Themes> {
    static DEV: std::sync::OnceLock<Option<Themes>> = std::sync::OnceLock::new();
    DEV.get_or_init(|| {
        let file = std::env::var("ATM_THEME_JSON").ok().filter(|f| !f.is_empty())?;
        match std::fs::read_to_string(&file).map_err(|e| e.to_string()).and_then(|text| serde_json::from_str::<serde_json::Value>(&text).map_err(|e| e.to_string())) {
            Ok(value) => Some(Themes::from_value(&value)),
            Err(error) => { eprintln!("ATM_THEME_JSON {file}: {error}"); None }
        }
    }).as_ref()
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
    fn add(&mut self, theme: &str, ms: f64) {
        self.frames += 1;
        self.total += ms;
        self.max = self.max.max(ms);
        if self.frames >= 120 {
            eprintln!("theme perf ({}): {} frames, avg {:.3} ms, max {:.3} ms", theme, self.frames, self.total / self.frames as f64, self.max);
            *self = Perf::default();
        }
    }
}
