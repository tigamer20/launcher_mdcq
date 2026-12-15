# Special themes v2: managed only from the admin site, with custom themes

Owner's decisions (2026-12-15):
- Themes are managed **only on the admin site**. In the launcher, the player has **no theme choice**: the only
  control is one switch in Paramètres, « Effets visuels » (activés / désactivés), for comfort or performance.
  The « Thème spécial » picker, the winter effect toggles and the amount selector are removed from both launchers.
- **Several themes can be on at once.** The launcher shows the **first enabled theme in the priority order**, and
  the admin can **reorder** that list (built-in and custom themes mixed).
- The admin can **create custom themes**: colours, ready-made effects (the built-in particle kinds and overlays),
  their own images (PNG/WebP/JPEG), and emojis as particles, plus other settings (size, speed, wind, direction,
  spin, sway, opacity...). A custom theme can start from scratch or as a copy of a built-in theme's look.

## pack.json / manifest.json: `themes`

Backward compatible with v1 (`{ winter: bool, christmas: bool, ... }`), which the released 2.0.1-dev reads: the 7
built-in booleans STAY at the top level of `themes`. The new keys are ignored by old launchers.

```jsonc
"themes": {
  "winter": true, "christmas": false, "easter": false, "spring": false,
  "summer": false, "fall": false, "halloween": false,          // built-in on/off (v1, unchanged)
  "order": ["halloween", "christmas", "c-saint-jean", "easter", "winter", "fall", "summer", "spring"],
  "custom": [
    {
      "id": "c-saint-jean",            // ^c-[a-z0-9-]{1,40}$, unique, never a built-in key
      "name": "Saint-Jean",            // 1..40 chars, shown in the admin site only
      "enabled": true,
      "accent": "#2f6fdb",             // JOUER button / accents; optional, #rrggbb
      "tint": "#0b2a66",               // background tint colour; optional, #rrggbb
      "tintStrength": 0.35,            // 0..1, default 0.3
      "layers": [                      // 0..8 layers, drawn in order (first = back)
        { "type": "particles", "kind": "confetti",
          "colors": ["#2f6fdb", "#ffffff"], // 0..6 colours (#rrggbb); empty = the kind's own colours
          "count": 120,                // 0..300 (scaled by window size like the built-ins)
          "size": [6, 12],             // px, min..max, each 2..96
          "speed": 1.0,                // 0..3 (1 = the kind's natural speed)
          "wind": 0.2,                 // -1..1 (horizontal drift; negative = to the left)
          "direction": "down",         // down | up | left | right | float
          "spin": true, "sway": 0.5,   // sway 0..1
          "opacity": 0.9 },            // 0.05..1
        { "type": "particles", "kind": "image", "image": "theme-assets/9f2c…e1.png",
          "count": 25, "size": [24, 40], "speed": 0.8, "wind": 0, "direction": "down",
          "spin": false, "sway": 0.3, "opacity": 1 },
        { "type": "garland", "colors": ["#2f6fdb", "#ffffff"] },
        { "type": "fog",  "color": "#2f6fdb", "opacity": 0.4 },
        { "type": "glow", "corner": "top-right", "color": "#ffd27a", "rays": true },   // sun-like; corner: top-left|top-right
        { "type": "moon" },
        { "type": "aurora", "colors": ["#3ddc84", "#7cc4ff"] }
      ]
    }
  ]
}
```

- Particle `kind`: `snow | petals | leaves | confetti | eggs | stars | sparkles | fireflies | bats | embers | image`
  (all already drawn by one of the 7 built-in themes, except `image`). `image` needs `image`.
- **Emojis are images**: the admin site renders the emoji to a 128x128 PNG in the browser (canvas) and uploads it
  like any image, so launchers never need an emoji font. The layer may keep `"emoji": "🎃"` for the admin UI only.
- Images: uploaded through the admin site, stored in `DATA_DIR/theme-assets/<sha256>.<png|webp|jpg>` (and kept on
  GitHub through storage.js like other data), served publicly at `GET /theme-assets/<sha256>.<ext>` with a long
  cache. NEVER under `files/` (that folder is synced into the players' game folders). Max 256 KB each, PNG / WebP /
  JPEG only (checked by magic bytes), max 8 images per theme, max 40 stored in total; unused images can be deleted.
  The layer's `image` is the path relative to the server URL.
- Built-in themes keep their own hand-made look and cannot be edited, but « Dupliquer » in the admin creates a
  custom theme with layers approximating that built-in (good starting point).

## Sanitizing (same rules in admin server, Electron and Rust)

- Missing/garbage `themes` → v1 defaults (winter on only), `order` = default priority
  `[halloween, christmas, easter, winter, fall, summer, spring]`, `custom` = [].
- `order`: keep known ids (built-in keys + existing custom ids) in the given order, drop unknowns and duplicates,
  then append missing built-ins in default priority order, then missing custom themes in their array order.
- Custom theme dropped if `id` invalid/duplicate/built-in; other fields clamped to their range or defaulted; layers
  of unknown `type`/`kind` dropped; `image` layer dropped if `image` doesn't match `^theme-assets/[0-9a-f]{64}\.(png|webp|jpg)$`.
- The active theme = the first id of `order` whose theme is enabled (built-in boolean, or custom `enabled`); none →
  base look. Player switch « Effets visuels » off → base look whatever the admin chose.
- Player settings: `settings.themeEffects` (bool, default true). Legacy: if `themeEffects` is absent and either
  `specialTheme == "none"` or `winter.style == "base"`, start with `themeEffects = false` (keeps the choice of
  players who had turned effects off). `specialTheme` is no longer read.

## Admin site

- Thèmes page/card (permission « Thèmes spéciaux »): one list of all themes (built-in + custom) in priority order,
  each row: drag handle and ▲▼ buttons (keyboard accessible), switch, name, badge « affiché » on the active one,
  for custom themes « Modifier » / « Supprimer » (confirm), for built-ins « Dupliquer ».
- Theme editor (custom): name, accent, tint + strength, layers list (add / remove / reorder), per-layer controls per
  type, image upload (file picker, drag-and-drop), emoji picker field (type or paste an emoji → rendered to PNG and
  uploaded), and a **live preview** canvas in the editor that draws the layers (same parameters).
- API (authenticated, CSRF/X-Admin header like the rest): `PUT /api/themes` (whole themes object or partial:
  `{ order }`, `{ key, enabled }`), `POST /api/themes/custom` (create/update one), `DELETE /api/themes/custom?id=`,
  `POST /api/theme-assets` (raw body upload, returns `{ path }`), `DELETE /api/theme-assets?path=` (refused if used).
- Note on the card: the official 1.5.1 ignores themes (stays winter); 2.0.1-dev reads only the built-in switches
  (no order, no custom themes); custom themes and order need the next launcher version.

## Launchers

- Read `pack.themes` from the pack (as now), sanitize, compute the active theme, apply live on pack refresh.
- Built-in themes: unchanged look. Custom themes: a generic renderer drawing the layers with the existing particle
  and overlay code, parameterised (count, size, speed, wind, direction, spin, sway, opacity, colours), plus accent and
  tint. Images: downloaded from `<serverUrl><path>` once, cached in `<userData>/theme-assets/` (checked against the
  sha256 in the file name), decoded (Rust: `image` crate already in Cargo.toml; Electron: Image()), drawn as sprites.
  A failed image download just skips that layer.
- Same exclusions as now (logo/title, Electron UI mask), pause while the game runs, reduced motion.
- Paramètres: remove the picker / winter toggles / amount; add the single « Effets visuels » switch.
