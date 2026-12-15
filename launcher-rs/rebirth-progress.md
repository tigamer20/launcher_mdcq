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
      The 4.7 and 13.3 pairs were replaced by 4.71 and 13.32: those times sit exactly on timing thresholds that
      f32 (Rust) and f64 (JS) round to opposite sides, so they compared different states.

Review fixes (2026-12-15):
- [x] Logo flight control point at the JS proportion 170/471 (exactly (330, 34) for a landing at (29, 20)).
- [x] Shards: `mkS` ported to tex.rs. Each shard's unlit and lit sprites (FROST clipped to stage and polygon,
      overlays, clipped outline) are baked into a CPU atlas (one 4096 page, or 2048 pages on small GPUs) and drawn
      once with the shard's alpha, like the JS atlas. This fixes the over-bright lit pass, the fade-out
      layering and the outline bleeding outside the polygon.
- [x] `Canvas::stroke`: open subpaths meeting end to end are chained into one polyline (real join, no double
      cap); endpoints shared by 3+ subpaths get no cap. Crack and vein junctions no longer stack additive caps.
- [x] Timeline driven by a clamped per-frame step (JS `dt = min(.1, ...)`) for the wait, the play clock, the exit
      and LT: a stall, drag or minimise slows the animation instead of skipping it.
- [x] Wait phase shows the old launcher (decoded synchronously) from its first frame until the assets are ready;
      the 3 s wait counts only once the animation is ready (JS `waitT`).
- [x] Text: laid out once at the unanimated size and drawn as glyph meshes transformed by the full matrix (scale,
      rotation, skew, clip rect). Card texts pre-warmed when the assets are uploaded. The font atlas no longer
      grows during the animation.
- [x] Skip link anchored to the bottom-right of the visible stage (it was off-screen in wide windows).

Dev env vars: `ATM_REBIRTH_FREEZE=<seconds>` (fixed t, lt = t), `ATM_REBIRTH_PERF=1` (frame build time to stderr).

Perf (release, Xvfb, llvmpipe, `ATM_REBIRTH_PERF=1`): render + finish average 0.07–0.42 ms per 120-frame window, max
0.8–1.3 ms (shatter). Font atlas constant through the whole run (16384x64 at 1x, 16384x128 at 2x). Asset build
about 0.37 s in release (the shard atlas adds about 0.15 s), on the background thread.

Known differences from the browser reference:
- The 6b zoom of the NEW image (up to 1.14) is dropped: the live launcher is revealed, unscaled.
- Curtains are ~5% dimmer (Skia rounding, see tex.rs notes).
- Text: egui layout, `middle` baseline may differ by 1–2 px. Scaled text is a magnified glyph mesh (slightly softer
  than Chromium's re-rasterised glyphs while the scale animates).
- The live launcher replaces the NEW screenshot from t≈5.2: its photo, buttons and status differ from the reference
  (this is most of the pixel difference in the 5.4+ pairs).
- Strokes are still blended per triangle: a side branch starting mid-edge, or segments crossing, add light where
  Chromium's single coverage mask would not (much smaller than before the chaining).
- The wordmark glint is a mint glow clipped to the real wordmark rect (no tinted wordmark image).

Remaining work / ideas:
- The shatter frames record up to ~1700 meshes (draw calls), most likely because particles alternate between the
  5 `spr` textures. Packing `spr`/`glo` into one atlas would batch them (not measured on a real GPU yet).
