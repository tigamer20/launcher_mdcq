# Plan: launcher Rust 2.0 (to resume in a new session)

Read this file first, then `PORTING.md` (rules for the Rust code). Work **solo, without multi-agent workflows**
(the owner asked to keep costs down). Commit to `rust-launcher` only; never push to `main` and never publish a
release without the owner's explicit request. Commit trailers:
`Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` and the session line.

## Goal
Replace the Electron launcher with a 100 % Rust one (egui, no webview). Installed players switch automatically on
their next start (no reinstall), see a "rebirth" animation, then a short tutorial. First delivery: a **dev (beta)
release** `[dev_update] [2.0.0] ...` once everything works and the owner says go.

## Decisions already made by the owner
- UI 100 % Rust (eframe/egui 0.38). Launcher only; the admin site and agent stay in Node.
- Full UX/UI redesign (`design/nouveau-look.html`, also published as an artifact). Tabs: Accueil / Nouvelles / Photos / Moi.
- **Home screen = option 2 "photo plein écran"** (`design/home-photo.png`, `design/home-photo.html`): a player
  screenshot from the gallery fills the window (carousel of gallery photos as today), credit pill "Photo de <name>"
  top right, dark gradient at the bottom for legibility; bottom-left "SAISON 3 · HIVER", big "All the Mod",
  status line (green dot, overlapping player heads, "3 joueurs : A, B et C"); bottom-right big green contextual
  button (Se connecter / Préparation 62 % · 1 min / Mise à jour / JOUER / Rejoindre quand même / Réparer) with a
  small line under it ("Modpack 9.2 à jour"). Snow falls over the photo. Everything else moves to Nouvelles
  (activity, event, news, amber dot on the tab when unread), Photos (gallery), Moi (profile, stats, settings).
- Visual language: Outfit font (bundled in `assets/fonts`, OFL), bg #0b0c0f, surfaces #14161b/#1b1e25/#252933,
  green #3ddc84/#1fa45a, amber #ffb347, red #ff5d5d, sky #7cc4ff. Frameless window 1000x620, min 860x540.
- Keep: winter style with its effects (snow physics, piles, wind, aurora, frost, gold flakes + aurore palette unlock),
  palettes, beta channel, live band, maintenance banner, Discord, dev section (Ctrl+Shift+D), photo submission,
  delete modpack, hide on launch, RAM setting.
- **Rebirth animation**: must be "époustouflante", original winter art (aurora/ice wings, our green hex "A" logo),
  NOT Discord's phoenix/logo. Reference: `design/anim-final.html` (canvas prototype made with only egui-compatible
  techniques: textures/tiles, paths, gradient meshes, additive glow sprites = premultiplied colours with alpha 0).
  Plays once after migration (settings `rebirthPending`), **replayable from the dev section**.
  In the launcher the welcome title card must STAY until the player clicks "Faire le tour" (starts the tutorial)
  or a small "Passer" link — the owner found it left too fast. In the prototype it holds ~6 s (T_OUT=12.4).
- **Tutorial** after the animation: 3-4 coach marks (big button, Nouvelles, Photos, Moi), skippable, shown once
  (`tutorialDone`), replayable from Paramètres and the dev section.
- **Reverse bridge Rust -> Electron for devs**: dev-section button "Revenir à Electron". Releases must keep the
  Electron installer under another name (e.g. `ATM-Electron-Setup.exe`, `ATM-Electron.AppImage` — add this to
  release.yml: build the NSIS/AppImage again under those names). Rust downloads + verifies it, sets
  `settings.stayOnElectron = true`, runs it (Windows `/S --force-run`) or swaps the AppImage. The Electron bridge
  must skip migration while `stayOnElectron` is true, and the Electron dev section gets "Revenir au launcher Rust"
  (clears the flag). `account.json` (Electron) is never deleted, so the login survives both ways.

## State of the code (branches pushed to origin)
- `rust-launcher`: foundation (paths, config, settings, http with rustls+ring+platform verifier, control,
  progress, download, unzip, semver, events), `PORTING.md`, fonts, design refs. Builds for Linux and
  `x86_64-pc-windows-gnu` (needs `apt-get install gcc-mingw-w64-x86-64` + `rustup target add x86_64-pc-windows-gnu`).
- Module ports, each reviewed then fixed — **merge the `-fix` branches** into `rust-launcher` (they all branch
  from b0d8042; conflicts expected only in `src/main.rs` mod lines and maybe `Cargo.toml` windows-sys features):
  - `rs/auth-fix`: auth.rs (system browser + loopback `http://localhost:<port>` + PKCE, Xbox/XSTS/Minecraft),
    account.rs (`account-rs.json`, DPAPI on Windows / 0600 on Linux, `--import-account` from stdin).
  - `rs/minecraft-fix`: Java runtime, version JSON, libraries/natives, assets, NeoForge installer, launch.
  - `rs/modpack-fix`: pack.rs (manifest types), modpack.rs, sync.rs, delete_modpack.
  - `rs/net-fix`: status.rs (SLP + SRV), discord.rs (IPC).
  - `rs/presence-fix`: presence.rs, gamestats.rs, api.rs (news, gallery cache, beta check...).
  - `rs/updater` (NOT reviewed-fixed: apply `UPDATER-REVIEW.md` findings first): updater.rs (GitHub releases, self-update swap), install.rs
    (Windows self-install, shortcuts, uninstall key), migrate.rs (`--migrated` cleanup, `--updated`).
- `rs/bridge-fix`: Electron bridge (`src/main/bridge.js`, wired in main.js, `tools/test-bridge.js` 32/32) and
  release.yml (Rust jobs, `tools/rust-version.js`, `tools/pe-imports.js`). Based on main; merge into
  `rust-launcher` too (different files).
- Read each branch's last commit message for its API and known gaps.

## CLI contract the Rust binary must honour (from the bridge)
- `--version`: print `CARGO_PKG_VERSION` on stdout, exit 0, no window, < 10 s (the bridge refuses to swap otherwise).
- `--import-account`: stdin one line `{"name","uuid","loginAt":<ms|null>,"refreshToken"}` then EOF; save; exit 0; no window; < 30 s.
- `--migrated`: normal GUI start right after the swap; Electron may still be alive ~1 s, so cleanup must retry.
  Clean: `<install>\ATM Launcher.exe.old`, Electron files in `%LOCALAPPDATA%\Programs\atm-launcher\` (resources/,
  locales/, *.dll, *.pak, *.bin, *.dat...), `<userData>/rust-migration/`, `<userData>/app/`, Chromium cache dirs;
  on Linux `<AppImage>.old`. Keep settings.json, account.json, account-rs.json, the photo cache. Set
  `rebirthPending: true`. The old NSIS "Uninstall ATM Launcher.exe" + its HKCU uninstall key must be replaced by
  ours (install.rs).
- Installer args from old launchers: `/S --force-run` and `--updated /S --force-run` (ATM-Setup.exe is now the Rust exe).

## Remaining work (in order) — milestone 1 = a dev release that works
1. Merge the branches above, make `cargo check` (both targets) + `cargo test` pass. Implement `--version`.
2. `app` core: state + background worker threads + channel to the UI, porting `src/main/main.js` orchestration
   (pack poll 15 s, server status 10 s, gallery cache, news, prepare() = NeoForge+Minecraft+modpack+files, play,
   install pause/cancel, login/logout, beta key, leave beta, update checks: startup, 5 min, then every 8 min,
   delete modpack, open folder, presence/stats/Discord).
3. egui UI per the design: custom title bar (drag, min/max/close), tabs, home photo, contextual button states,
   install progress (steps java/neoforge/minecraft/modpack/files + pause/cancel), Nouvelles, Photos (viewer +
   submit photo via rfd on Windows / zenity-free fallback), Moi (profile, stats from the site, settings),
   toasts, problem cards (Réparer/Réessayer/Jouer en solo), offline notice, maintenance + live, dev section.
4. Winter snow (port `src/renderer/winter.js` physics) and palettes.
5. Rebirth animation (port `design/anim-final.html`) + tutorial; replay buttons in dev section.
6. Reverse bridge (see above) on both sides.
7. Test: `cargo test`, run under Xvfb (`xvfb-run`) and screenshot, test the bridge with `ATM_GITHUB_API` fake.
   Mojang/Microsoft hosts are blocked in the cloud container: test those paths with local fakes.
8. Push `rust-launcher`, ask the owner, then merge to main with `[dev_update] [2.0.0] ...` (+ CHANGELOG section).
   Watch the release run (`gh api repos/tigamer20/launcher_mdcq/actions/runs`), both Rust assets must exist.

## Before the release, tell the owner
- Add `http://localhost` as a redirect URI (platform "Mobile and desktop applications") in the Azure app
  registration of client id `953ced3c-a8b2-4cc3-996e-5dca8ea30d57`; otherwise only migrated accounts work and new
  logins fail.
- Linux binary needs glibc ≥ 2.35 (ubuntu-22.04 build); older systems stay on Electron (the bridge probes first).
