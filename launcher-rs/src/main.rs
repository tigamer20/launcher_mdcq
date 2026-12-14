#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![allow(dead_code)]

mod config;
mod control;
mod download;
mod events;
mod http;
mod modpack;
mod pack;
mod paths;
mod progress;
mod semver;
mod settings;
mod sync;
mod unzip;

fn main() {
    println!("ATM Launcher {} — {}", config::VERSION, paths::root().display());
}
