#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![allow(dead_code)]

mod config;
mod control;
mod discord;
mod download;
mod events;
mod http;
mod paths;
mod progress;
mod semver;
mod settings;
mod status;
mod unzip;

fn main() {
    println!("ATM Launcher {} — {}", config::VERSION, paths::root().display());
}
