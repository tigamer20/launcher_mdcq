#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![allow(dead_code)]

mod account;
mod auth;
mod config;
mod control;
mod download;
mod events;
mod http;
mod paths;
mod progress;
mod semver;
mod settings;
mod unzip;

fn main() {
    // Migration: the Electron bridge pipes the decrypted account in (see account::import_from_stdin).
    if std::env::args_os().any(|a| a == "--import-account") {
        std::process::exit(account::import_from_stdin());
    }
    println!("ATM Launcher {} — {}", config::VERSION, paths::root().display());
}
