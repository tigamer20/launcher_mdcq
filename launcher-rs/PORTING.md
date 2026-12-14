# Porting the Electron launcher to Rust

The Rust launcher (this folder) replaces the Electron app in `../src`. It must behave the same, keep the same
data on disk, and be updated into automatically (no reinstall). The JS files in `../src/main/` are the spec:
port their behaviour faithfully (same URLs, same JSON fields, same French messages, same edge cases), then adapt
to Rust idioms.

## Rules
- **Only the crates already in Cargo.toml.** They were security-scanned (organisation rule). If you truly need
  another crate, do not add it: write the code yourself or report the need.
- Blocking code on threads (no async runtime). HTTP: `crate::http` (`api()`, `files()`, `get_json`, `get_bytes`,
  `post_json`). Errors: `crate::http::Result<T>` (boxed error). User-facing messages in French, like the JS.
- Downloads: `crate::download::{Task, download_all, download_one, is_valid, sha1_file, sha256_file}`.
  Pause/cancel: `crate::control` (`checkpoint()`, `track(child)` + `control::wait(&child)` for child processes).
- Installation progress: `crate::events::{Status, Step, OnStatus}`; download progress: `crate::progress::Tracker`
  then `Status::download(step, text, &progress)`.
- Paths: `crate::paths` (`root()`, `user_data()`, `instance_dir(season)`, `settings_file()`); settings:
  `crate::settings::{load, save}`; config: `crate::config::{get, server, github_api, VERSION}`.
- Windows-only code behind `#[cfg(windows)]` using `windows-sys` (add a feature to the existing windows-sys line
  in Cargo.toml if you need one); Linux code behind `#[cfg(not(windows))]`. It must compile for both:
  `cargo check` and `cargo check --target x86_64-pc-windows-gnu` (install the target with rustup if missing).
- Hide console windows of child processes on Windows (`CREATE_NO_WINDOW` via `std::os::windows::process::CommandExt`).
- Unit tests for the pure parts (`cargo test`). Tests needing the network must be `#[ignore]`.
- No `unwrap()` on data from the network or disk. No panics in library code.
- Comments explain why, short, in English (like the JS).
