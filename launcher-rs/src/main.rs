#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![allow(dead_code)]

mod account;
mod config;
mod control;
mod download;
mod events;
mod http;
mod install;
mod migrate;
mod paths;
mod progress;
mod semver;
mod settings;
mod unzip;
mod updater;

fn main() {
    println!("ATM Launcher {} — {}", config::VERSION, paths::root().display());
}
