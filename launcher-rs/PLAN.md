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
  In the launcher the animation NEVER closes by itself: the final title card stays with two buttons,
  "Faire le tour des nouveautés" (starts the tutorial) and "Non merci" (closes, marks tutorial done). A small
  "Passer l’animation" link only jumps to that final card (owner request 2026-12-15). Prototype: T_OUT=12.4.
- **Tutorial** after the animation: 3-4 coach marks (big button, Nouvelles, Photos, Moi), skippable, shown once
  (`tutorialDone`), replayable from Paramètres and the dev section.
- **Reverse bridge Rust -> Electron for devs**: dev-section button "Revenir à Electron". Releases must keep the
  Electron installer under another name (e.g. `ATM-Electron-Setup.exe`, `ATM-Electron.AppImage` — add this to
  release.yml: build the NSIS/AppImage again under those names). Rust downloads + verifies it, sets
  `settings.stayOnElectron = true`, runs it (Windows `/S --force-run`) or swaps the AppImage. The Electron bridge
  must skip migration while `stayOnElectron` is true, and the Electron dev section gets "Revenir au launcher Rust"
  (clears the flag). `account.json` (Electron) is never deleted, so the login survives both ways.

## State of the code (2026-12-14)
- All module ports and updater fixes are integrated on `rust-launcher`; do not cherry-pick the old `rs/*-fix`
  branches again. `--version`, account import, and migration startup handling are implemented.
- `launcher-rs/src/app.rs` now owns egui state, background polling (manifest 15 s, server status 10 s, updates at
  startup, 5 min, then every 8 min), cached gallery photos, news, login/logout, beta controls, verified updates,
  modpack install/sync, Minecraft launch, game stats, Discord, folder opening, settings, photo submission, and the
  basic Accueil / Nouvelles / Photos / Moi screens. Pause/resume/cancel are wired to `control.rs`.
- UI includes a custom frameless title bar, home photo carousel, snow flake physics/ground piles, winter toggles,
  beta controls, and first-run tutorial. The rebirth animation is the native egui port of `design/anim-final.html`
  (`src/app/rebirth/`, progress in `rebirth-progress.md`), wired into `intro.rs`: assets built on a thread, locked
  wait showing frame t=0, skip link, end card with "Faire le tour des nouveautés" / "Non merci", logo landing on the
  real title-bar mark. Dev-only env vars: `ATM_REBIRTH_FREEZE=<seconds>` renders that fixed timeline time while the
  intro is Rebirth (deterministic screenshots); `ATM_REBIRTH_PERF=1` prints frame build time (render + finish) to
  stderr every 120 frames.
- Special themes **v2** (contract: `design/THEMES-V2.md`, the source of truth; `themes2-rust` branch): `crate::themes`
  sanitizes `pack.themes` exactly like the contract (v1 booleans, `order` merge, custom themes/layers clamped, image
  path check without regex) and picks the first enabled theme of `order`; the player only has the « Effets visuels »
  switch in Paramètres (`settings.themeEffects`, legacy: absent + `specialTheme` "none" or `winter.style` "base" →
  false; the switch also writes `specialTheme`/`winter.style` for older launchers). The picker, winter toggles and
  amount are gone (winter draws every effect at the "Normale" amount). Built-ins keep their look (`src/app/themes/`
  winter.rs, seasonal.rs; painters shared as functions: garland, sun, moon, egg_with, aurora). Custom themes:
  `src/app/themes/custom.rs` draws each layer in order (particles of every kind, image sprites, garland, fog,
  glow+rays, moon, aurora), plus tint and accent (kicker + big button). Images: a thread fetches
  `<serverUrl><path>` once into `<userData>/theme-assets/`, checks sha256 == file name, decodes with `image`
  (limits 4096 px / 64 MB, reduced to ≤ 128 px), then an egui texture; a failure skips the layer. Defaults the
  contract leaves open (keep in sync with Electron/admin): particles count 80, size [6,12] (reordered when swapped), speed 1, wind 0,
  direction down, spin false, sway 0.3, opacity 1; tintStrength 0.3; custom `enabled` false; empty name → id; at most 50 custom themes and 8 layers; `emoji` kept on image layers only (≤ 8 chars);
  fog #ffffff 0.4; glow top-right #ffd27a rays false; colours accepted in either case. Paused in game; reduced
  motion from the OS or `ATM_REDUCED_MOTION=1`. Dev-only: `ATM_THEME=<key>|none` forces a built-in;
  `ATM_THEME_JSON=<file>` replaces `pack.themes` with that themes object (preview a custom theme without a server;
  images come from `ATM_SERVER_URL` or a file already in `<userData>/theme-assets/<sha256>.<ext>`);
  `ATM_THEME_PERF=1` prints layer cost every 120 frames.
- The Rust -> Electron fallback is wired on both sides. Release jobs now build `ATM-Electron-Setup.exe` and
  `ATM-Electron.AppImage` with SHA-256 files; verify those workflow builds in CI before a dev release.
- Latest pushed commit: `87f1dcd` on `rust-launcher`. Recent validation: Linux and Windows GNU `cargo check` pass;
  `cargo test` passes (136 passed, 4 ignored); Electron bridge tests pass (32/32); `--version` prints `2.0.0`.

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
1. **Done:** module integration, reviewed updater fixes, `--version`, Linux/Windows checks and Rust tests.
2. **Mostly implemented:** finish parity gaps in the app core, including the developer-only no-server launch path,
   logged-out/admin kick handling in the launch flow, and graceful window/game state recovery on process errors.
3. **In progress:** finish design fidelity and missing UI states (contextual action button, offline/problem cards,
   repair/retry/solo actions, full profile/stats and news/photo presentation). Check the app visually at 1000x620.
4. **Partial:** base snow movement, cursor wind/bounce, gold flakes and ground accumulation are ported. Still port
   accumulation on cards/buttons, button gust/shards, all winter palette choices and their unlock rules.
5. **Mostly done:** native rebirth animation ported and wired (see `rebirth-progress.md` for the remaining visual
   differences against the browser reference; screenshots in `design/rebirth-shots/`).
6. **Implemented, needs release validation:** both directions of the Electron bridge and named fallback assets.
   Verify Windows NSIS/AppImage output names and test switching both ways with a fake GitHub release.
7. **Partial:** Rust tests (136 passed, 4 ignored) and Electron bridge tests (32/32) pass. Still run the Rust UI under
   Xvfb and capture a screenshot; test reverse-bridge downloads with `ATM_GITHUB_API`. Mojang/Microsoft hosts may
   be inaccessible in CI, so keep those paths on local fakes.
8. **Pending:** once the remaining work is complete, build and verify the dev artifacts on CI. The owner asked to
   push a dev version; do not merge/publish to `main` until the launcher works and the release assets are verified.

## Before the release, tell the owner
- Add `http://localhost` as a redirect URI (platform "Mobile and desktop applications") in the Azure app
  registration of client id `953ced3c-a8b2-4cc3-996e-5dca8ea30d57`; otherwise only migrated accounts work and new
  logins fail.
- Linux binary needs glibc ≥ 2.35 (ubuntu-22.04 build); older systems stay on Electron (the bridge probes first).
