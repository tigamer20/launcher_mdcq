#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![allow(dead_code)]

mod api;
mod config;
mod control;
mod download;
mod events;
mod gamestats;
mod http;
mod paths;
mod presence;
mod progress;
mod semver;
mod settings;
mod unzip;

fn main() {
    println!("ATM Launcher {} — {}", config::VERSION, paths::root().display());
}
