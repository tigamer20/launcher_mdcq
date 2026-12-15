#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![allow(dead_code)]

mod account;
mod app;
mod api;
mod auth;
mod config;
mod control;
mod discord;
mod download;
mod events;
mod gamestats;
mod http;
mod install;
mod minecraft;
mod migrate;
mod modpack;
mod pack;
mod paths;
mod presence;
mod progress;
mod semver;
mod settings;
mod status;
mod sync;
mod unzip;
mod updater;

fn main() {
    if std::env::args_os().any(|arg| arg == "--version") {
        println!("{}", config::VERSION);
        return;
    }
    if std::env::args_os().any(|arg| arg == "--import-account") {
        std::process::exit(account::import_from_stdin());
    }
    if let migrate::Startup::Exit(code) = migrate::handle_env_args() {
        std::process::exit(code);
    }
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([1000.0, 620.0]).with_min_inner_size([860.0, 540.0]).with_decorations(false),
        ..Default::default()
    };
    if let Err(error) = eframe::run_native("ATM Launcher", options, Box::new(|cc| Ok(Box::new(app::LauncherApp::new(&cc.egui_ctx))))) {
        eprintln!("Impossible de démarrer le launcher : {error}");
        std::process::exit(1);
    }
}
