# Native rebirth animation port — progress

Source of truth: `design/anim-source.js` (script of the interactive preview, images stripped).
Target: `src/app/rebirth/`, wired into `src/app/intro.rs`.

- [x] `common.rs` — constants, easing, mulberry32 RNG (bit-exact test).
- [x] `canvas.rs` — Canvas2D-like API on egui meshes (paths, fills, even-odd, strokes, gradients, images, text).
      Self-intersecting outlines are split into simple loops before ear clipping (wing veil spike).
- [x] `tex.rs` — CPU textures (glow sprites, DARK, feathers, RAY, curtains, frost from old-launcher.png).
- [x] `scene.rs` — shards/edges (seed 42), particles (seed 2026), bird kinematics, logo geometry.
- [x] `render.rs` — sections 1–9; background drawn only outside the iris so the real launcher shows through.
      Landing ping sparks are moved from the JS point (29,20) to the real title-bar mark.
- [x] `bird.rs` / `card.rs` — drawBird, drawLogo, drawCard (2 buttons, hits).
- [x] Wired into `intro.rs`: assets built on a background thread at start (and on replay), Waiting = render(0)
      locked, Rebirth with skip (t jumps to T_DIM), card held at T_HOLD, exit T_OUT..T_END+0.4 then tour or done.
      Title-bar anchors `mark` and `wordmark` give the landing point and glint rect.
- [x] Xvfb screenshots vs browser reference: `design/rebirth-shots/rust-<t>.png` / `web-<t>.png`.

Dev env vars: `ATM_REBIRTH_FREEZE=<seconds>` (fixed t, lt = t), `ATM_REBIRTH_PERF=1` (frame build time to stderr).

Perf (release, Xvfb): render + finish average 0.13–0.51 ms per 120-frame window, max 2.7 ms (shatter/particles).

Known differences from the browser reference:
- The 6b zoom of the NEW image (up to 1.14) is dropped: the live launcher is revealed, unscaled.
- The chest hexagon at t≈4.7 is a little less bright than in Chromium.
- Curtains are ~5% dimmer (Skia rounding, see tex.rs notes).
- Text: egui layout, `middle` baseline may differ by 1–2 px; text ignores rotation/skew and the clip rect.
- The wordmark glint is a mint glow clipped to the real wordmark rect (no tinted wordmark image).
