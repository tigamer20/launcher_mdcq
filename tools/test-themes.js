#!/usr/bin/env node
// Tests for src/renderer/themes-core.js (special themes v2, design/THEMES-V2.md: what the admin turned on, in which
// order, the custom themes, what the player sees), without
// Electron. Usage: node tools/test-themes.js
const assert = require('assert/strict');
const fs = require('fs');
const os = require('os');
const path = require('path');
const core = require('../src/renderer/themes-core');
const { buildManifest } = require('./build-manifest');

const tests = [];
const test = (name, fn) => tests.push({ name, fn });
const only = (...keys) => Object.fromEntries(core.KEYS.map((k) => [k, keys.includes(k)]));

test('keys, labels and priority', () => {
  assert.deepEqual(core.KEYS, ['winter', 'christmas', 'easter', 'spring', 'summer', 'fall', 'halloween']);
  assert.deepEqual(core.LABELS, { winter: 'Hiver', christmas: 'Noël', easter: 'Pâques', spring: 'Printemps', summer: 'Été', fall: 'Automne', halloween: 'Halloween' });
  assert.deepEqual(core.PRIORITY, ['halloween', 'christmas', 'easter', 'winter', 'fall', 'summer', 'spring']);
  assert.deepEqual([...core.PRIORITY].sort(), [...core.KEYS].sort());
});

const DEFAULT_ORDER = ['halloween', 'christmas', 'easter', 'winter', 'fall', 'summer', 'spring'];
const builtins = (clean) => Object.fromEntries(core.KEYS.map((k) => [k, clean[k]]));
const HASH = 'a'.repeat(64);
const img = (ext = 'png') => `theme-assets/${HASH}.${ext}`;

test('missing or garbage themes: winter only, default order, no custom theme (old data)', () => {
  for (const raw of [undefined, null, 'oui', 3, [], [true]]) {
    assert.deepEqual(core.sanitizeThemes(raw), { ...only('winter'), order: DEFAULT_ORDER, custom: [] });
  }
});

test('v1 booleans: missing keys get their default, unknown keys are ignored', () => {
  assert.deepEqual(builtins(core.sanitizeThemes({ halloween: true, pirate: true })), only('winter', 'halloween'));
  assert.deepEqual(builtins(core.sanitizeThemes({ winter: false })), only());
  assert.equal('pirate' in core.sanitizeThemes({ pirate: true }), false);
  assert.deepEqual(builtins(core.sanitizeThemes({ winter: 'false', christmas: 1, easter: 'true', spring: null, summer: {}, fall: true })), only('winter', 'fall'));
  assert.deepEqual(builtins(core.sanitizeThemes({ winter: 0 })), only('winter'));
});

test('order: known ids kept in order, unknowns and duplicates dropped, missing built-ins then customs appended', () => {
  const custom = [{ id: 'c-a', enabled: true }, { id: 'c-b' }, { id: 'c-c' }];
  const clean = core.sanitizeThemes({ order: ['c-b', 'winter', 'pirate', 'winter', 'c-zzz', 7, 'christmas', 'c-b'], custom });
  assert.deepEqual(clean.order, ['c-b', 'winter', 'christmas', 'halloween', 'easter', 'fall', 'summer', 'spring', 'c-a', 'c-c']);
  assert.deepEqual(core.sanitizeThemes({ order: 'halloween' }).order, DEFAULT_ORDER);
  assert.deepEqual(core.sanitizeThemes({ order: ['spring', 'summer'] }).order, ['spring', 'summer', 'halloween', 'christmas', 'easter', 'winter', 'fall']);
});

test('custom themes: invalid, duplicate or built-in ids dropped', () => {
  const ids = (custom) => core.sanitizeThemes({ custom }).custom.map((c) => c.id);
  assert.deepEqual(ids([{ id: 'c-ok' }, { id: 'c-ok' }, { id: 'winter' }, { id: 'c-' }, { id: 'C-UP' }, { id: 'x-abc' }, { id: 'c-a_b' }, { id: `c-${'a'.repeat(41)}` }, { id: `c-${'a'.repeat(40)}` }, { id: 3 }, null, 'c-str', { id: 'c-saint-jean-2' }]),
    ['c-ok', `c-${'a'.repeat(40)}`, 'c-saint-jean-2']);
  assert.deepEqual(core.sanitizeThemes({ custom: 'nope' }).custom, []);
  assert.equal(core.sanitizeThemes({ custom: Array.from({ length: 60 }, (_, i) => ({ id: `c-t${i}` })) }).custom.length, 50);
});

test('custom theme fields: clamped or defaulted', () => {
  const [a, b] = core.sanitizeThemes({
    custom: [
      { id: 'c-a', name: '  Saint-Jean  ', enabled: true, accent: '#2F6FDB', tint: '#0b2a66', tintStrength: 3, layers: [] },
      { id: 'c-b', name: 'x'.repeat(60), enabled: 'yes', accent: 'blue', tint: '#12345', tintStrength: 'fort' },
    ],
  }).custom;
  assert.deepEqual(a, { id: 'c-a', name: 'Saint-Jean', enabled: true, accent: '#2f6fdb', tint: '#0b2a66', tintStrength: 1, layers: [] });
  assert.deepEqual(b, { id: 'c-b', name: 'x'.repeat(40), enabled: false, tintStrength: 0.3, layers: [] });
  assert.equal(core.sanitizeThemes({ custom: [{ id: 'c-n' }] }).custom[0].name, 'c-n');
  assert.equal(core.sanitizeThemes({ custom: [{ id: 'c-n', tintStrength: -1 }] }).custom[0].tintStrength, 0);
});

test('particle layers: clamped, defaults, unknown kinds dropped', () => {
  const layers = core.sanitizeThemes({ custom: [{ id: 'c-a', layers: [
    { type: 'particles', kind: 'confetti', colors: ['#2F6FDB', 'red', '#ffffff', '#000000', '#111111', '#222222', '#333333', '#444444'], count: 999.6, size: [120, 1], speed: -2, wind: 4, direction: 'sideways', spin: 'no', sway: 2, opacity: 0 },
    { type: 'particles', kind: 'unicorns' },
    { type: 'particles' },
    { type: 'particles', kind: 'snow' },
    { type: 'particles', kind: 'leaves', count: 12.4, size: [10, 30], speed: 2.5, wind: -0.5, direction: 'left', spin: false, sway: 0.2, opacity: 0.5 },
  ] }] }).custom[0].layers;
  assert.deepEqual(layers, [
    { type: 'particles', kind: 'confetti', colors: ['#2f6fdb', '#ffffff', '#000000', '#111111', '#222222', '#333333'], count: 300, size: [2, 96], speed: 0, wind: 1, direction: 'down', spin: false, sway: 1, opacity: 0.05 },
    { type: 'particles', kind: 'snow', colors: [], count: 80, size: [6, 12], speed: 1, wind: 0, direction: 'down', spin: false, sway: 0.3, opacity: 1 },
    { type: 'particles', kind: 'leaves', colors: [], count: 12, size: [10, 30], speed: 2.5, wind: -0.5, direction: 'left', spin: false, sway: 0.2, opacity: 0.5 },
  ]);
  for (const kind of core.PARTICLE_KINDS.filter((k) => k !== 'image')) {
    assert.equal(core.sanitizeLayer({ type: 'particles', kind }).kind, kind);
    assert.deepEqual(core.sanitizeLayer({ type: 'particles', kind, size: [30, 10] }).size, [10, 30]);
  }
});

test('image layers: only theme-assets/<sha256>.<png|webp|jpg>', () => {
  const ok = (image) => core.sanitizeLayer({ type: 'particles', kind: 'image', image, emoji: '🎃' });
  for (const ext of ['png', 'webp', 'jpg']) assert.equal(ok(img(ext)).image, img(ext));
  assert.equal(ok(img()).emoji, '🎃');
  assert.equal(core.sanitizeLayer({ type: 'particles', kind: 'image', image: img(), emoji: '🎃🎃🎃🎃🎃' }).emoji, undefined); // > 8 chars
  assert.equal(core.sanitizeLayer({ type: 'particles', kind: 'confetti', emoji: '🎃' }).emoji, undefined); // image layers only
  for (const bad of [undefined, '', img('gif'), img('jpeg'), `theme-assets/${'A'.repeat(64)}.png`, `theme-assets/${'a'.repeat(63)}.png`, `/theme-assets/${HASH}.png`,
    `files/${HASH}.png`, `theme-assets/../${HASH}.png`, `https://evil.example/theme-assets/${HASH}.png`, `theme-assets/${HASH}.png?x=1`, `theme-assets/${HASH}.png\n`]) {
    assert.equal(ok(bad), null, String(bad));
  }
});

test('overlay layers: defaults and clamping, unknown types dropped, at most 8 layers', () => {
  assert.deepEqual(core.sanitizeLayer({ type: 'garland', colors: ['#2f6fdb', 'nope'] }), { type: 'garland', colors: ['#2f6fdb'] });
  assert.deepEqual(core.sanitizeLayer({ type: 'garland' }), { type: 'garland', colors: [] });
  assert.deepEqual(core.sanitizeLayer({ type: 'fog', color: '#2F6FDB', opacity: 7 }), { type: 'fog', color: '#2f6fdb', opacity: 1 });
  assert.deepEqual(core.sanitizeLayer({ type: 'fog' }), { type: 'fog', color: '#ffffff', opacity: 0.4 });
  assert.deepEqual(core.sanitizeLayer({ type: 'glow', corner: 'top-left', color: '#ffd27a', rays: true }), { type: 'glow', corner: 'top-left', color: '#ffd27a', rays: true });
  assert.deepEqual(core.sanitizeLayer({ type: 'glow', corner: 'bottom', rays: 1 }), { type: 'glow', corner: 'top-right', color: '#ffd27a', rays: false });
  assert.deepEqual(core.sanitizeLayer({ type: 'moon', size: 4 }), { type: 'moon' });
  assert.deepEqual(core.sanitizeLayer({ type: 'aurora', colors: ['#3ddc84', '#7cc4ff'] }), { type: 'aurora', colors: ['#3ddc84', '#7cc4ff'] });
  assert.equal(core.sanitizeLayer({ type: 'lasers' }), null);
  assert.equal(core.sanitizeLayer('moon'), null);
  const many = Array.from({ length: 12 }, (_, i) => (i === 0 ? { type: 'nope' } : { type: 'moon' }));
  assert.equal(core.sanitizeCustom({ id: 'c-a', layers: many }).layers.length, 8);
});

test('sanitizing is idempotent (main process, then the window)', () => {
  const raw = { christmas: true, order: ['c-a', 'christmas'], custom: [{ id: 'c-a', name: 'A', enabled: true, accent: '#ABCDEF', layers: [{ type: 'particles', kind: 'image', image: img(), emoji: '⭐' }, { type: 'garland' }] }] };
  const once = core.sanitizeThemes(raw);
  assert.deepEqual(core.sanitizeThemes(JSON.parse(JSON.stringify(once))), once);
});

test('active theme: the first enabled id of the order', () => {
  const custom = [{ id: 'c-a', enabled: true }, { id: 'c-b', enabled: false }];
  assert.equal(core.activeTheme(only('winter', 'halloween'), {}), 'halloween');
  assert.equal(core.activeTheme(only('spring', 'summer', 'fall'), {}), 'fall');
  assert.equal(core.activeTheme(undefined, {}), 'winter');
  assert.equal(core.activeTheme({ ...only('winter', 'halloween'), order: ['winter'] }, {}), 'winter');
  assert.equal(core.activeTheme({ ...only('winter'), custom }, {}), 'winter'); // c-a comes after the built-ins
  assert.equal(core.activeTheme({ ...only('winter'), order: ['c-b', 'c-a'], custom }, {}), 'c-a');
  assert.equal(core.activeTheme({ ...only(), custom }, {}), 'c-a');
  assert.equal(core.activeTheme({ ...only(), custom: [{ id: 'c-b', enabled: false }] }, {}), null);
  assert.equal(core.activeTheme(only(), {}), null);
  assert.deepEqual(core.enabledThemes({ ...only('easter', 'winter'), order: ['winter', 'c-a'], custom }), ['winter', 'c-a', 'easter']);
  assert.equal(core.customTheme(core.sanitizeThemes({ custom }), 'c-a').id, 'c-a');
  assert.equal(core.customTheme(core.sanitizeThemes({ custom }), 'winter'), null);
});

test('« Effets visuels » off: the base look whatever the admin chose', () => {
  const themes = { ...only('winter', 'halloween'), custom: [{ id: 'c-a', enabled: true }], order: ['c-a'] };
  assert.equal(core.activeTheme(themes, { themeEffects: false }), null);
  assert.equal(core.activeTheme(themes, { themeEffects: true }), 'c-a');
});

test('player setting themeEffects, and the legacy migration', () => {
  assert.equal(core.themeEffects({}), true);
  assert.equal(core.themeEffects(null), true);
  assert.equal(core.themeEffects({ themeEffects: false }), false);
  assert.equal(core.themeEffects({ themeEffects: true, specialTheme: 'none', winter: { style: 'base' } }), true); // present: wins
  assert.equal(core.themeEffects({ themeEffects: 'false' }), true); // not a boolean: as if absent
  assert.equal(core.themeEffects({ specialTheme: 'none' }), false); // « Aucun » in 2.0.1
  assert.equal(core.themeEffects({ winter: { style: 'base' } }), false); // « Style de base » before themes existed
  assert.equal(core.themeEffects({ specialTheme: 'auto', winter: { style: 'base' } }), false);
  assert.equal(core.themeEffects({ specialTheme: 'fall' }), true); // a chosen theme is no longer read
  assert.equal(core.themeEffects({ specialTheme: 'auto', winter: { style: 'winter' } }), true);
  assert.equal(core.themeEffects({ winter: 'base' }), true);
});

test('end to end: old settings with « Aucun » keep the base look', () => {
  assert.equal(core.activeTheme(only('winter', 'christmas'), { specialTheme: 'none', winter: { style: 'winter' } }), null);
  assert.equal(core.activeTheme(only('winter'), { winter: { style: 'base', effects: {}, amount: 1 } }), null);
});

test('pack.json themes reach the public manifest the launchers read', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'atm-themes-test-'));
  try {
    const themes = { ...only('christmas', 'winter'), order: ['c-a', 'christmas'], custom: [{ id: 'c-a', name: 'A', enabled: true, layers: [{ type: 'moon' }] }] };
    fs.writeFileSync(path.join(dir, 'pack.json'), JSON.stringify({ name: 'Test', version: '1', themes, betaKey: 'secret' }));
    buildManifest(dir);
    const manifest = JSON.parse(fs.readFileSync(path.join(dir, 'manifest.json'), 'utf8'));
    assert.deepEqual(manifest.themes, themes);
    assert.deepEqual(core.sanitizeThemes(manifest.themes), core.sanitizeThemes(themes));
    assert.equal(core.sanitizeThemes(manifest.themes).custom[0].id, 'c-a');
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('Paramètres has the « Effets visuels » switch, and no theme picker or winter effect toggles', () => {
  const html = fs.readFileSync(path.join(__dirname, '..', 'src', 'renderer', 'index.html'), 'utf8');
  assert.ok(html.includes('id="theme-effects-choice"'));
  for (const gone of ['special-theme-choice', 'winter-effects', 'snow-amount', 'data-effect=']) assert.equal(html.includes(gone), false, gone);
});

test('the window loads the theme scripts before app.js', () => {
  const html = fs.readFileSync(path.join(__dirname, '..', 'src', 'renderer', 'index.html'), 'utf8');
  const order = ['themes-core.js', 'winter.js', 'seasons.js', 'app.js'].map((f) => html.indexOf(`<script src="${f}"></script>`));
  assert.ok(order.every((i) => i > 0), 'every script is referenced');
  assert.deepEqual([...order].sort((a, b) => a - b), order);
});

let failed = 0;
for (const { name, fn } of tests) {
  try {
    fn();
    console.log(`ok   ${name}`);
  } catch (err) {
    failed += 1;
    console.log(`FAIL ${name}\n     ${err.stack.split('\n').slice(0, 3).join('\n     ')}`);
  }
}
console.log(`\n${tests.length - failed}/${tests.length} tests passed`);
process.exit(failed ? 1 : 0);
