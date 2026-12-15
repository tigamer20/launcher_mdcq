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
mod telemetry;
mod themes;
mod unzip;
mod updater;

fn main() {
    telemetry::mark_process_start();
    if std::env::args_os().any(|arg| arg == "--version") {
        println!("{}", config::VERSION);
        return;
    }
    if std::env::args_os().any(|arg| arg == "--import-account") {
        std::process::exit(account::import_from_stdin());
    }
    let start = match migrate::handle_env_args() {
        migrate::Startup::Exit(code) => std::process::exit(code),
        migrate::Startup::Run(start) => start,
    };
    telemetry::init();
    if let Some(report) = &start.migrated {
        telemetry::send(telemetry::Event::Migration {
            target: config::VERSION.into(),
            outcome: telemetry::Outcome::Success,
            step: None,
            reason: (!report.failed.is_empty()).then(|| format!("{} élément(s) d'Electron non supprimé(s)", report.failed.len())),
        });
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
