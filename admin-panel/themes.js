// Special themes of the launchers (seasonal overlays), v2: see design/THEMES-V2.md (the contract shared with
// src/renderer/themes-core.js and launcher-rs/src/themes.rs, keep the three in sync).
//
// pack.json keeps "themes" and the launchers read it from manifest.json (same object):
//   { winter: bool, christmas: bool, ...     the 7 built-in switches (v1, read by the released 2.0.1-dev)
//     order: [id, ...],                      priority order: the launcher shows the first enabled theme
//     custom: [{ id, name, enabled, accent, tint, tintStrength, layers: [...] }] }   themes made on the admin site
//
// sanitize() never throws: garbage gives defaults, out-of-range values are clamped, unknown things are dropped.
// The change functions (applyChange, upsertCustom, removeCustom) are for the admin API: they refuse bad requests
// with a 400 error and a French message.

const crypto = require('crypto');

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
// Default priority order (v1 rule, and where missing built-ins are appended in v2).
const PRIORITY = ['halloween', 'christmas', 'easter', 'winter', 'fall', 'summer', 'spring'];

const PARTICLE_KINDS = ['snow', 'petals', 'leaves', 'confetti', 'eggs', 'stars', 'sparkles', 'fireflies', 'bats', 'embers', 'image'];
const LAYER_TYPES = ['particles', 'garland', 'fog', 'glow', 'moon', 'aurora'];
const DIRECTIONS = ['down', 'up', 'left', 'right', 'float'];
const CORNERS = ['top-left', 'top-right'];
const ID_RE = /^c-[a-z0-9-]{1,40}$/;
const COLOR_RE = /^#[0-9a-f]{6}$/;
const IMAGE_RE = /^theme-assets\/[0-9a-f]{64}\.(png|webp|jpg)$/;
const MAX_CUSTOM = 50; // not in the contract: keeps pack.json small
const MAX_LAYERS = 8;
const MAX_COLORS = 6;
const MAX_NAME = 40;

// Uploaded images (theme-assets/<sha256>.<ext>)
const MAX_ASSET_SIZE = 256 * 1024;
const MAX_ASSETS = 40;
const MAX_IMAGES_PER_THEME = 8;
const ASSET_FILE_RE = /^[0-9a-f]{64}\.(png|webp|jpg)$/;
const ASSET_TYPES = { png: 'image/png', webp: 'image/webp', jpg: 'image/jpeg' };

// Defaults of the fields a layer may omit.
const PARTICLE_DEFAULTS = { count: 80, size: [6, 12], speed: 1, wind: 0, direction: 'down', spin: false, sway: 0.3, opacity: 1 };
const DEFAULT_TINT_STRENGTH = 0.3;
const DEFAULT_FOG = { color: '#ffffff', opacity: 0.4 };
const DEFAULT_GLOW = { corner: 'top-right', color: '#ffd27a', rays: false };

const isObject = (value) => value !== null && typeof value === 'object' && !Array.isArray(value);
const own = (object, key) => isObject(object) && Object.hasOwn(object, key);
const fail = (message, status = 400) => Object.assign(new Error(message), { status });

/** A number clamped to [min, max]; not a finite number -> fallback. */
function clamp(value, min, max, fallback) {
  if (typeof value !== 'number' || !Number.isFinite(value)) return fallback;
  return Math.min(max, Math.max(min, value));
}
const round2 = (value) => Math.round(value * 100) / 100;
const color = (value) => (typeof value === 'string' && COLOR_RE.test(value.toLowerCase()) ? value.toLowerCase() : null);
const colors = (value) => (Array.isArray(value) ? value.map(color).filter(Boolean).slice(0, MAX_COLORS) : []);

/** One layer, cleaned; null when it must be dropped (unknown type or kind, image layer without a valid image). */
function sanitizeLayer(input) {
  if (!isObject(input) || !LAYER_TYPES.includes(input.type)) return null;
  switch (input.type) {
    case 'particles': {
      if (!PARTICLE_KINDS.includes(input.kind)) return null;
      const layer = { type: 'particles', kind: input.kind };
      if (input.kind === 'image') {
        if (typeof input.image !== 'string' || !IMAGE_RE.test(input.image)) return null;
        layer.image = input.image;
        if (typeof input.emoji === 'string' && input.emoji.trim()) layer.emoji = [...input.emoji.trim()].slice(0, 8).join('');
      } else {
        layer.colors = colors(input.colors);
      }
      const d = PARTICLE_DEFAULTS;
      layer.count = Math.round(clamp(input.count, 0, 300, d.count));
      let size = Array.isArray(input.size) && input.size.length === 2 ? input.size : d.size;
      size = size.map((v, i) => Math.round(clamp(v, 2, 96, d.size[i])));
      layer.size = size[0] <= size[1] ? size : [size[1], size[0]];
      layer.speed = round2(clamp(input.speed, 0, 3, d.speed));
      layer.wind = round2(clamp(input.wind, -1, 1, d.wind));
      layer.direction = DIRECTIONS.includes(input.direction) ? input.direction : d.direction;
      layer.spin = typeof input.spin === 'boolean' ? input.spin : d.spin;
      layer.sway = round2(clamp(input.sway, 0, 1, d.sway));
      layer.opacity = round2(clamp(input.opacity, 0.05, 1, d.opacity));
      return layer;
    }
    case 'garland':
    case 'aurora':
      return { type: input.type, colors: colors(input.colors) };
    case 'fog':
      return { type: 'fog', color: color(input.color) || DEFAULT_FOG.color, opacity: round2(clamp(input.opacity, 0.05, 1, DEFAULT_FOG.opacity)) };
    case 'glow':
      return {
        type: 'glow',
        corner: CORNERS.includes(input.corner) ? input.corner : DEFAULT_GLOW.corner,
        color: color(input.color) || DEFAULT_GLOW.color,
        rays: typeof input.rays === 'boolean' ? input.rays : DEFAULT_GLOW.rays,
      };
    case 'moon':
      return { type: 'moon' };
    default:
      return null;
  }
}

const cleanName = (value) => (typeof value === 'string' ? value.replace(/\s+/g, ' ').trim().slice(0, MAX_NAME).trim() : '');

/** One custom theme, cleaned (the id is checked by the caller). */
function sanitizeCustom(input) {
  const theme = { id: input.id, name: cleanName(input.name) || input.id, enabled: input.enabled === true };
  const accent = color(input.accent);
  const tint = color(input.tint);
  if (accent) theme.accent = accent;
  if (tint) theme.tint = tint;
  theme.tintStrength = round2(clamp(input.tintStrength, 0, 1, DEFAULT_TINT_STRENGTH));
  theme.layers = (Array.isArray(input.layers) ? input.layers : []).map(sanitizeLayer).filter(Boolean).slice(0, MAX_LAYERS);
  return theme;
}

/** The whole themes object, from whatever pack.themes holds (contract: design/THEMES-V2.md, « Sanitizing »). */
function sanitize(input) {
  const source = isObject(input) ? input : {};
  const result = {};
  for (const key of KEYS) result[key] = own(source, key) && typeof source[key] === 'boolean' ? source[key] : THEMES[key].default;

  const custom = [];
  const seen = new Set();
  for (const item of Array.isArray(source.custom) ? source.custom : []) {
    if (!isObject(item) || typeof item.id !== 'string' || !ID_RE.test(item.id) || KEYS.includes(item.id) || seen.has(item.id)) continue;
    seen.add(item.id);
    custom.push(sanitizeCustom(item));
    if (custom.length >= MAX_CUSTOM) break;
  }

  result.order = mergeOrder(source.order, custom.map((t) => t.id));
  result.custom = custom;
  return result;
}

/**
 * Known ids in the given order (no unknowns, no duplicates), then the missing built-ins in default priority
 * order, then the missing custom themes in their array order.
 */
function mergeOrder(order, customIds) {
  const known = new Set([...KEYS, ...customIds]);
  const result = [];
  for (const id of Array.isArray(order) ? order : []) {
    if (typeof id === 'string' && known.has(id) && !result.includes(id)) result.push(id);
  }
  for (const id of [...PRIORITY, ...customIds]) if (!result.includes(id)) result.push(id);
  return result;
}

const isEnabled = (clean, id) => (KEYS.includes(id) ? clean[id] === true : clean.custom.some((t) => t.id === id && t.enabled));

/** The theme the launchers show: the first enabled id of `order`, or null (base look). */
function activeTheme(themes) {
  const clean = sanitize(themes);
  return clean.order.find((id) => isEnabled(clean, id)) || null;
}
// v1 name, kept for older callers.
const autoTheme = activeTheme;

/** Display name of a theme id (built-in label or custom name). */
function themeName(clean, id) {
  if (KEYS.includes(id)) return THEMES[id].label;
  return clean.custom.find((t) => t.id === id)?.name || id;
}

/** The distinct images a theme uses. */
const themeImages = (theme) => [...new Set((theme.layers || []).filter((l) => l.type === 'particles' && l.kind === 'image').map((l) => l.image))];

/** Every image path used by some custom theme -> names of the themes using it. */
function usedAssets(themes) {
  const clean = sanitize(themes);
  const used = new Map();
  for (const theme of clean.custom) {
    for (const image of themeImages(theme)) used.set(image, [...(used.get(image) || []), theme.name]);
  }
  return used;
}

// ---------------------------------------------------------------------------
// Changes from the admin API
// ---------------------------------------------------------------------------

/**
 * Strict version of one custom theme for a save: refuses what sanitize would silently drop, so the admin
 * knows. `options.hasImage(path)` (optional) says whether an uploaded image exists.
 */
function validateCustom(input, options = {}) {
  if (!isObject(input)) throw fail('Thème invalide');
  if (typeof input.id !== 'string' || !ID_RE.test(input.id)) throw fail('Identifiant de thème invalide');
  if (!cleanName(input.name)) throw fail('Le thème doit avoir un nom');
  if (typeof input.name === 'string' && input.name.trim().length > MAX_NAME) throw fail(`Nom trop long (${MAX_NAME} caractères maximum)`);
  for (const [field, label] of [['accent', 'accent'], ['tint', 'teinte']]) {
    if (input[field] !== undefined && input[field] !== null && input[field] !== '' && !color(input[field])) {
      throw fail(`Couleur d'${label} invalide (format #rrggbb)`);
    }
  }
  const layers = input.layers === undefined ? [] : input.layers;
  if (!Array.isArray(layers)) throw fail('« layers » doit être une liste');
  if (layers.length > MAX_LAYERS) throw fail(`${MAX_LAYERS} calques maximum par thème`);
  layers.forEach((layer, i) => {
    if (sanitizeLayer(layer)) return;
    const image = isObject(layer) && layer.type === 'particles' && layer.kind === 'image';
    throw fail(image ? `Calque ${i + 1} : image manquante ou invalide` : `Calque ${i + 1} : type ou genre inconnu`);
  });
  const theme = sanitizeCustom({ ...input, name: input.name });
  const images = themeImages(theme);
  if (images.length > MAX_IMAGES_PER_THEME) throw fail(`${MAX_IMAGES_PER_THEME} images maximum par thème`);
  if (options.hasImage) {
    const missing = images.find((image) => !options.hasImage(image));
    if (missing) throw fail('Une image du thème est introuvable sur le serveur : téléverse-la de nouveau');
  }
  return theme;
}

/**
 * PUT /api/themes. body (one of):
 *   { key, enabled }                      turns one theme (built-in key or custom id) on or off
 *   { order: [...] }                      new priority order (merged with the contract's rule)
 *   { winter: bool, ..., order, custom }  whole or partial themes object (only the given fields change)
 *   { themes: { ... } }                   the same, wrapped (v1 form: { themes: { key: bool } })
 */
function applyChange(current, body, options = {}) {
  const clean = sanitize(current);
  if (!isObject(body)) throw fail('Requête invalide');

  if (own(body, 'key')) {
    if (typeof body.enabled !== 'boolean') throw fail('« enabled » doit être vrai ou faux');
    if (KEYS.includes(body.key)) {
      clean[body.key] = body.enabled;
      return clean;
    }
    const theme = typeof body.key === 'string' && clean.custom.find((t) => t.id === body.key);
    if (!theme) throw fail('Thème inconnu');
    theme.enabled = body.enabled;
    return clean;
  }

  const changes = isObject(body.themes) ? body.themes : body;
  let changed = false;
  for (const key of KEYS) {
    if (!own(changes, key)) continue;
    if (typeof changes[key] !== 'boolean') throw fail(`Valeur invalide pour le thème « ${THEMES[key].label} »`);
    clean[key] = changes[key];
    changed = true;
  }
  if (own(changes, 'custom')) {
    if (!Array.isArray(changes.custom)) throw fail('« custom » doit être une liste');
    const ids = new Set();
    clean.custom = changes.custom.map((item) => {
      const theme = validateCustom(item, options);
      if (ids.has(theme.id)) throw fail(`Identifiant en double : ${theme.id}`);
      ids.add(theme.id);
      return theme;
    });
    if (clean.custom.length > MAX_CUSTOM) throw fail(`${MAX_CUSTOM} thèmes personnalisés maximum`);
    changed = true;
  }
  if (own(changes, 'order')) {
    if (!Array.isArray(changes.order)) throw fail('« order » doit être une liste');
    clean.order = changes.order;
    changed = true;
  }
  if (!changed) throw fail('Aucun thème connu dans la requête');
  return sanitize(clean);
}

/** A new custom id from a name: c-<slug>, unique among `taken`. */
function newCustomId(name, taken = []) {
  const slug = String(name || '')
    .normalize('NFD').replace(/[̀-ͯ]/g, '')
    .toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '')
    .slice(0, 32).replace(/-+$/, '') || 'theme';
  const used = new Set(taken);
  if (!used.has(`c-${slug}`)) return `c-${slug}`;
  for (let i = 2; i < 1000; i += 1) if (!used.has(`c-${slug}-${i}`)) return `c-${slug}-${i}`;
  return `c-${slug}-${crypto.randomBytes(3).toString('hex')}`;
}

/**
 * POST /api/themes/custom: creates (no id, or an unknown id) or updates (known id) one custom theme.
 * A new theme is off unless `enabled` says otherwise, and goes first in the order (turning it on shows it).
 * Returns { themes, theme }.
 */
function upsertCustom(current, body, options = {}) {
  const clean = sanitize(current);
  const input = isObject(body) && isObject(body.theme) ? body.theme : body;
  if (!isObject(input)) throw fail('Thème invalide');
  const index = typeof input.id === 'string' ? clean.custom.findIndex((t) => t.id === input.id) : -1;
  const id = index >= 0 ? input.id : input.id === undefined || input.id === null || input.id === '' ? newCustomId(input.name, clean.custom.map((t) => t.id)) : input.id;
  if (KEYS.includes(id)) throw fail('Les thèmes intégrés ne se modifient pas : utilise « Dupliquer »');
  const enabled = typeof input.enabled === 'boolean' ? input.enabled : index >= 0 ? clean.custom[index].enabled : false;
  const theme = validateCustom({ ...input, id, enabled }, options);
  if (index >= 0) {
    clean.custom[index] = theme;
  } else {
    if (clean.custom.length >= MAX_CUSTOM) throw fail(`${MAX_CUSTOM} thèmes personnalisés maximum`);
    clean.custom.push(theme);
    clean.order = [id, ...clean.order];
  }
  return { themes: sanitize(clean), theme };
}

/** DELETE /api/themes/custom?id=: removes one custom theme. */
function removeCustom(current, id) {
  const clean = sanitize(current);
  if (KEYS.includes(id)) throw fail('Les thèmes intégrés ne se suppriment pas (désactive-les)');
  if (!clean.custom.some((t) => t.id === id)) throw fail('Thème introuvable', 404);
  clean.custom = clean.custom.filter((t) => t.id !== id);
  clean.order = clean.order.filter((x) => x !== id);
  return sanitize(clean);
}

// ---------------------------------------------------------------------------
// Uploaded images
// ---------------------------------------------------------------------------

/** 'png' | 'webp' | 'jpg' from the file's first bytes (magic numbers), or null. */
function detectImage(buffer) {
  if (!Buffer.isBuffer(buffer) || buffer.length < 12) return null;
  if (buffer.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]))) return 'png';
  if (buffer[0] === 0xff && buffer[1] === 0xd8 && buffer[2] === 0xff) return 'jpg';
  if (buffer.toString('latin1', 0, 4) === 'RIFF' && buffer.toString('latin1', 8, 12) === 'WEBP') return 'webp';
  return null;
}

/**
 * Checks an uploaded image and returns { name, path, type } (name = <sha256>.<ext>), or throws 400/413.
 */
function checkAsset(buffer) {
  if (!Buffer.isBuffer(buffer) || buffer.length === 0) throw fail('Fichier vide');
  if (buffer.length > MAX_ASSET_SIZE) throw fail('Image trop grosse (256 Ko maximum)', 413);
  const ext = detectImage(buffer);
  if (!ext) throw fail('Format non pris en charge : PNG, WebP ou JPEG seulement');
  const name = `${crypto.createHash('sha256').update(buffer).digest('hex')}.${ext}`;
  return { name, path: `theme-assets/${name}`, type: ASSET_TYPES[ext] };
}

/** File name of an image path ("theme-assets/<sha>.<ext>"), or null when it isn't one. */
const assetFileName = (imagePath) => (typeof imagePath === 'string' && IMAGE_RE.test(imagePath) ? imagePath.slice('theme-assets/'.length) : null);

module.exports = {
  THEMES, KEYS, PRIORITY, PARTICLE_KINDS, LAYER_TYPES, DIRECTIONS, CORNERS, ID_RE, IMAGE_RE, ASSET_FILE_RE, ASSET_TYPES,
  MAX_LAYERS, MAX_COLORS, MAX_ASSET_SIZE, MAX_ASSETS, MAX_IMAGES_PER_THEME, PARTICLE_DEFAULTS,
  sanitize, sanitizeLayer, mergeOrder, activeTheme, autoTheme, themeName, themeImages, usedAssets,
  applyChange, upsertCustom, removeCustom, newCustomId, validateCustom, detectImage, checkAsset, assetFileName,
};
