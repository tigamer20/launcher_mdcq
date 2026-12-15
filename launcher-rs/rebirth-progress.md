# Native rebirth animation port — progress

Source of truth: `design/anim-source.js` (script of the interactive preview, images stripped).
Target: `src/app/rebirth/` (not yet declared in `app.rs`, so it does not compile into the app yet).

- [x] `common.rs` — constants, easing, mulberry32 RNG (bit-exact test).
- [x] `canvas.rs` — Canvas2D-like API stubs (todo!()) — to implement.
- [ ] `tex.rs` — CPU textures (glow sprites, DARK, feathers, RAY, curtains, frost from old-launcher.png).
- [ ] `scene.rs` — shards/edges (seed 42), particles (seed 2026), bird kinematics, logo geometry.
- [ ] `render.rs` — sections 1–9; background drawn only outside the iris so the real launcher shows through.
- [ ] `bird.rs` / `card.rs` — drawBird, drawLogo, drawCard (2 buttons, skip link, hits).
- [ ] Wire into `intro.rs` (Waiting = render(0) locked, hold card, exit, tour), test under Xvfb.

Next step: finish the API stubs (tex/scene/render/card), then run the parallel workflow (one agent per file).
