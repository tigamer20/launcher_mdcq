// Special themes (Hiver, Noël, Pâques, ...): which ones the admin turned on (pack.themes, from the admin website)
// and which one the player sees (settings.specialTheme). Pure functions, shared by the main process (require) and
// the window (window.themesCore); tested by tools/test-themes.js.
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
  // "Automatique" shows the first theme the admin turned on, in this order.
  const PRIORITY = ['halloween', 'christmas', 'easter', 'winter', 'fall', 'summer', 'spring'];
  // Old data (no "themes" in pack.json) keeps today's look: winter only.
  const DEFAULTS = { winter: true, christmas: false, easter: false, spring: false, summer: false, fall: false, halloween: false };

  /** pack.themes -> { winter: bool, ... } with every key; unknown keys ignored, bad values get the default. */
  function sanitizeThemes(raw) {
    const src = raw && typeof raw === 'object' && !Array.isArray(raw) ? raw : {};
    const out = {};
    for (const key of KEYS) out[key] = typeof src[key] === 'boolean' ? src[key] : DEFAULTS[key];
    return out;
  }

  /** The themes the admin turned on, in priority order. */
  function enabledThemes(themes) {
    const clean = sanitizeThemes(themes);
    return PRIORITY.filter((key) => clean[key]);
  }

  /** settings.specialTheme, cleaned: 'auto' | 'none' | a theme key. Before it existed, winter.style 'base' (or 'classic') meant none. */
  function playerChoice(settings) {
    const s = settings && typeof settings === 'object' ? settings : {};
    const choice = s.specialTheme;
    if (choice === 'auto' || choice === 'none' || KEYS.includes(choice)) return choice;
    // ('classic' was written by early builds of the Rust launcher for the same choice.)
    if (choice === undefined && s.winter && (s.winter.style === 'base' || s.winter.style === 'classic')) return 'none';
    return 'auto';
  }

  /** The theme to show: a key, or null for the base look. A chosen theme the admin turned off falls back to auto. */
  function resolveTheme(themes, choice) {
    const enabled = enabledThemes(themes);
    if (choice === 'none' || !enabled.length) return null;
    if (KEYS.includes(choice) && enabled.includes(choice)) return choice;
    return enabled[0];
  }

  return { KEYS, LABELS, PRIORITY, DEFAULTS, sanitizeThemes, enabledThemes, playerChoice, resolveTheme };
});
