#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![allow(dead_code)]

mod account;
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
    println!("ATM Launcher {} — {}", config::VERSION, paths::root().display());
}
