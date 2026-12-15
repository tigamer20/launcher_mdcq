// Special themes v2 (design/THEMES-V2.md): which themes the admin turned on, in which priority order, the custom
// themes made on the admin website, and the one the player sees. The player only has « Effets visuels » (on/off).
// Pure functions, shared by the main process (require) and the window (window.themesCore); tested by
// tools/test-themes.js. Same rules as the admin site (admin-panel) and the Rust launcher (src/themes.rs).
(function (root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.themesCore = api;
})(typeof self !== 'undefined' ? self : this, () => {
  const KEYS = ['winter', 'christmas', 'easter', 'spring', 'summer', 'fall', 'halloween'];
  const LABELS = {
    winter: 'Hiver',
    christmas: 'Noël',
    easter: 'Pâques',
    spring: 'Printemps',
    summer: 'Été',
    fall: 'Automne',
    halloween: 'Halloween',
  };
  // Default priority: the first enabled theme of `order` is shown.
  const PRIORITY = ['halloween', 'christmas', 'easter', 'winter', 'fall', 'summer', 'spring'];
  // Old data (no "themes" in pack.json) keeps today's look: winter only.
  const DEFAULTS = { winter: true, christmas: false, easter: false, spring: false, summer: false, fall: false, halloween: false };

  const PARTICLE_KINDS = ['snow', 'petals', 'leaves', 'confetti', 'eggs', 'stars', 'sparkles', 'fireflies', 'bats', 'embers', 'image'];
  const LAYER_TYPES = ['particles', 'garland', 'fog', 'glow', 'moon', 'aurora'];
  const DIRECTIONS = ['down', 'up', 'left', 'right', 'float'];
  const CORNERS = ['top-left', 'top-right'];
  const ID = /^c-[a-z0-9-]{1,40}$/;
  const COLOR = /^#[0-9a-fA-F]{6}$/;
  const IMAGE = /^theme-assets\/[0-9a-f]{64}\.(png|webp|jpg)$/;
  const MAX_LAYERS = 8;
  const MAX_COLORS = 6;
  const MAX_CUSTOM = 50;

  const isObject = (v) => Boolean(v) && typeof v === 'object' && !Array.isArray(v);
  const num = (v, min, max, fallback) => (typeof v === 'number' && Number.isFinite(v) ? Math.min(max, Math.max(min, v)) : fallback);
  const bool = (v, fallback) => (typeof v === 'boolean' ? v : fallback);
  const color = (v) => (typeof v === 'string' && COLOR.test(v) ? v.toLowerCase() : null);
  const colors = (v) => (Array.isArray(v) ? v.map(color).filter(Boolean).slice(0, MAX_COLORS) : []);
  const oneOf = (v, list, fallback) => (list.includes(v) ? v : fallback);

  /** One layer of a custom theme, clamped; null when its type/kind is unknown or its image path is not allowed. */
  function sanitizeLayer(raw) {
    if (!isObject(raw) || !LAYER_TYPES.includes(raw.type)) return null;
    switch (raw.type) {
      case 'particles': {
        if (!PARTICLE_KINDS.includes(raw.kind)) return null;
        if (raw.kind === 'image' && !(typeof raw.image === 'string' && IMAGE.test(raw.image))) return null;
        const size = Array.isArray(raw.size) ? raw.size : [];
        let lo = num(size[0], 2, 96, 6), hi = num(size[1], 2, 96, Math.max(lo, 12));
        if (lo > hi) [lo, hi] = [hi, lo];
        const layer = {
          type: 'particles',
          kind: raw.kind,
          colors: colors(raw.colors),
          count: Math.round(num(raw.count, 0, 300, 80)),
          size: [lo, hi],
          speed: num(raw.speed, 0, 3, 1),
          wind: num(raw.wind, -1, 1, 0),
          direction: oneOf(raw.direction, DIRECTIONS, 'down'),
          spin: bool(raw.spin, false),
          sway: num(raw.sway, 0, 1, 0.3),
          opacity: num(raw.opacity, 0.05, 1, 1),
        };
        if (raw.kind === 'image') {
          layer.image = raw.image;
          if (typeof raw.emoji === 'string' && raw.emoji.length <= 8) layer.emoji = raw.emoji; // admin UI only
        }
        return layer;
      }
      case 'garland':
        return { type: 'garland', colors: colors(raw.colors) };
      case 'fog':
        return { type: 'fog', color: color(raw.color) || '#ffffff', opacity: num(raw.opacity, 0.05, 1, 0.4) };
      case 'glow':
        return { type: 'glow', corner: oneOf(raw.corner, CORNERS, 'top-right'), color: color(raw.color) || '#ffd27a', rays: bool(raw.rays, false) };
      case 'moon':
        return { type: 'moon' };
      case 'aurora':
        return { type: 'aurora', colors: colors(raw.colors) };
      default:
        return null;
    }
  }

  /** One custom theme, clamped; null when its id is invalid (duplicates are checked by sanitizeThemes). */
  function sanitizeCustom(raw) {
    if (!isObject(raw) || typeof raw.id !== 'string' || !ID.test(raw.id)) return null;
    const name = typeof raw.name === 'string' ? raw.name.trim().slice(0, 40) : '';
    const theme = {
      id: raw.id,
      name: name || raw.id,
      enabled: bool(raw.enabled, false),
      tintStrength: num(raw.tintStrength, 0, 1, 0.3),
      layers: (Array.isArray(raw.layers) ? raw.layers : []).map(sanitizeLayer).filter(Boolean).slice(0, MAX_LAYERS),
    };
    const accent = color(raw.accent), tint = color(raw.tint);
    if (accent) theme.accent = accent;
    if (tint) theme.tint = tint;
    return theme;
  }

  /**
   * pack.themes -> { winter: bool, ...the 7 built-ins, order: [ids], custom: [themes] }.
   * Missing/garbage -> winter only, default order, no custom theme.
   */
  function sanitizeThemes(raw) {
    const src = isObject(raw) ? raw : {};
    const out = {};
    for (const key of KEYS) out[key] = typeof src[key] === 'boolean' ? src[key] : DEFAULTS[key];
    const custom = [];
    const seen = new Set(KEYS);
    for (const item of Array.isArray(src.custom) ? src.custom : []) {
      const theme = sanitizeCustom(item);
      if (custom.length >= MAX_CUSTOM) break;
      if (!theme || seen.has(theme.id)) continue;
      seen.add(theme.id);
      custom.push(theme);
    }
    const known = new Set([...KEYS, ...custom.map((c) => c.id)]);
    const order = [];
    for (const id of Array.isArray(src.order) ? src.order : []) if (typeof id === 'string' && known.has(id) && !order.includes(id)) order.push(id);
    for (const id of PRIORITY) if (!order.includes(id)) order.push(id);
    for (const c of custom) if (!order.includes(c.id)) order.push(c.id);
    out.order = order;
    out.custom = custom;
    return out;
  }

  /** settings.themeEffects (« Effets visuels »). Absent: off for players who had turned the effects off before. */
  function themeEffects(settings) {
    const s = isObject(settings) ? settings : {};
    if (typeof s.themeEffects === 'boolean') return s.themeEffects;
    if (s.specialTheme === 'none' || (isObject(s.winter) && s.winter.style === 'base')) return false;
    return true;
  }

  /** The custom theme with this id, or null. */
  function customTheme(themes, id) {
    return (themes && Array.isArray(themes.custom) ? themes.custom : []).find((c) => c.id === id) || null;
  }

  /** Ids of the enabled themes, in priority order. */
  function enabledThemes(themes) {
    const clean = sanitizeThemes(themes);
    return clean.order.filter((id) => (KEYS.includes(id) ? clean[id] : customTheme(clean, id)?.enabled));
  }

  /** The theme to show: a built-in key or a custom id, or null for the base look. */
  function activeTheme(themes, settings) {
    if (!themeEffects(settings)) return null;
    return enabledThemes(themes)[0] || null;
  }

  return {
    KEYS, LABELS, PRIORITY, DEFAULTS, PARTICLE_KINDS, IMAGE,
    sanitizeThemes, sanitizeCustom, sanitizeLayer, themeEffects, customTheme, enabledThemes, activeTheme,
  };
});
