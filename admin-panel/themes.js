// Special themes of the launchers (seasonal overlays). The admin turns each one on or off; pack.json keeps
// "themes": { winter: bool, christmas: bool, ... } and the launchers read it from manifest.json (same object).
//
// Contract shared with the launchers (src/renderer, launcher-rs/src/pack.rs): missing field or missing key gives
// the default below (winter on, the others off, like before themes existed), unknown keys are ignored and a
// non-boolean value gives the default of that key.

const THEMES = {
  winter: { label: 'Hiver', default: true },
  christmas: { label: 'Noël', default: false },
  easter: { label: 'Pâques', default: false },
  spring: { label: 'Printemps', default: false },
  summer: { label: 'Été', default: false },
  fall: { label: 'Automne', default: false },
  halloween: { label: 'Halloween', default: false },
};
const KEYS = Object.keys(THEMES);
// When several themes are on, the launcher shows the first one of this list (unless the player picks one).
const PRIORITY = ['halloween', 'christmas', 'easter', 'winter', 'fall', 'summer', 'spring'];

const isObject = (value) => value !== null && typeof value === 'object' && !Array.isArray(value);

/** The 7 booleans, from whatever pack.themes holds (or `fallback`, an already clean object, for missing keys). */
function sanitize(input, fallback = null) {
  const source = isObject(input) ? input : {};
  const result = {};
  for (const key of KEYS) {
    const base = fallback && typeof fallback[key] === 'boolean' ? fallback[key] : THEMES[key].default;
    result[key] = Object.hasOwn(source, key) && typeof source[key] === 'boolean' ? source[key] : base;
  }
  return result;
}

/**
 * Applies a change from the admin website to the current pack.themes and returns the new clean object.
 * body: { themes: { key: bool, ... } } (only the given keys change) or { key, enabled }.
 */
function applyChange(current, body) {
  const fail = (message) => Object.assign(new Error(message), { status: 400 });
  const clean = sanitize(current);
  if (!isObject(body)) throw fail('Requête invalide');
  if (isObject(body.themes)) {
    const changes = Object.entries(body.themes).filter(([key]) => KEYS.includes(key));
    if (!changes.length) throw fail('Aucun thème connu dans la requête');
    for (const [key, value] of changes) {
      if (typeof value !== 'boolean') throw fail(`Valeur invalide pour le thème « ${THEMES[key].label} »`);
      clean[key] = value;
    }
    return clean;
  }
  if (!KEYS.includes(body.key)) throw fail('Thème inconnu');
  if (typeof body.enabled !== 'boolean') throw fail('« enabled » doit être vrai ou faux');
  clean[body.key] = body.enabled;
  return clean;
}

/** The theme a launcher shows by default ('auto') with these themes, or null for none. */
const autoTheme = (themes) => PRIORITY.find((key) => sanitize(themes)[key]) || null;

module.exports = { THEMES, KEYS, PRIORITY, sanitize, applyChange, autoTheme };
