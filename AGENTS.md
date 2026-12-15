# Instructions for coding agents (Codex, Claude, ...)

Current project: rewriting the Electron launcher (`src/`) in Rust (`launcher-rs/`), on the `rust-launcher` branch.

1. Read `launcher-rs/PLAN.md` (decisions, state, remaining work, migration contract) and `launcher-rs/PORTING.md`
   (rules for the Rust code) before doing anything.
2. Work on the `rust-launcher` branch. Never push to `main` and never create a release (`[dev_update]` /
   `[off_update]` commits on main trigger releases) unless the owner explicitly asks.
3. Do not add Rust crates that are not already in `launcher-rs/Cargo.toml` (they were security-reviewed);
   write the code yourself or ask the owner first.
4. Checks before every commit, from `launcher-rs/`:
   `cargo check && cargo check --target x86_64-pc-windows-gnu && cargo test`
   Setup if missing: `rustup target add x86_64-pc-windows-gnu` and `apt-get install -y gcc-mingw-w64-x86-64`.
5. The commit trailers mentioned in PLAN.md are for Claude sessions only; use your own convention.
6. User-facing text in the launcher is French (Québec).

## Handoff note (2026-12-14)

`launcher-rs/PLAN.md` is the source of truth for current progress and the next tasks. The Rust app core and initial
egui UI are working; winter effects have a basic Rust port; the reverse Electron bridge is wired. Latest code
commit pushed to `rust-launcher`: `87f1dcd`. Linux and Windows GNU checks pass; Rust tests: 136 passed, 4 ignored;
Electron bridge tests: 32/32. No dev release has been published. Continue from the partial items in PLAN.md; do not
repeat module merges or the completed foundation work.
