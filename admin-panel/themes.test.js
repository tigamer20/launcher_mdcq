// Unit tests for themes.js (no dependencies):  node admin-panel/themes.test.js
const assert = require('assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const themes = require('./themes');
const { buildManifest } = require('../tools/build-manifest');
const { PERMISSIONS } = require('./accounts');

const V1 = { winter: true, christmas: false, easter: false, spring: false, summer: false, fall: false, halloween: false };
const ORDER = ['halloween', 'christmas', 'easter', 'winter', 'fall', 'summer', 'spring'];
const DEFAULTS = { ...V1, order: ORDER, custom: [] };
const IMG = `theme-assets/${'a'.repeat(64)}.png`;
const IMG2 = `theme-assets/${'b'.repeat(64)}.webp`;
const v1Of = (clean) => Object.fromEntries(themes.KEYS.map((k) => [k, clean[k]]));
const tests = [];
const test = (name, fn) => tests.push([name, fn]);
const badRequest = (fn, pattern) => assert.throws(fn, (err) => err.status === 400 && (!pattern || pattern.test(err.message)));

test('the 7 keys, French labels and priority of the contract', () => {
  assert.deepStrictEqual(themes.KEYS, ['winter', 'christmas', 'easter', 'spring', 'summer', 'fall', 'halloween']);
  assert.deepStrictEqual(
    themes.KEYS.map((k) => themes.THEMES[k].label),
    ['Hiver', 'Noël', 'Pâques', 'Printemps', 'Été', 'Automne', 'Halloween'],
  );
  assert.deepStrictEqual(themes.PRIORITY, ['halloween', 'christmas', 'easter', 'winter', 'fall', 'summer', 'spring']);
  assert.deepStrictEqual([...themes.PRIORITY].sort(), [...themes.KEYS].sort());
});

test('missing field or wrong type gives the defaults (winter on, the others off)', () => {
  for (const input of [undefined, null, 'winter', 42, true, [], ['winter']]) {
    assert.deepStrictEqual(themes.sanitize(input), DEFAULTS, `input ${JSON.stringify(input)}`);
  }
  assert.deepStrictEqual(themes.sanitize({}), DEFAULTS);
});

test('missing keys and non-boolean values take the default of that key, unknown keys are dropped', () => {
  const clean = themes.sanitize({ christmas: true, winter: 'false', halloween: 1, fall: null, easter: false, snow: true, __proto__: { spring: true } });
  assert.deepStrictEqual(clean, { ...DEFAULTS, christmas: true });
  assert.deepStrictEqual(Object.keys(clean), [...themes.KEYS, 'order', 'custom']);
  assert.deepStrictEqual(themes.sanitize({ winter: false }), { ...DEFAULTS, winter: false });
  const all = Object.fromEntries(themes.KEYS.map((k) => [k, true]));
  assert.deepStrictEqual(v1Of(themes.sanitize(all)), all);
});

test('applyChange: { key, enabled } changes one theme and keeps the others', () => {
  const current = { ...DEFAULTS, halloween: true };
  assert.deepStrictEqual(themes.applyChange(current, { key: 'christmas', enabled: true }), { ...current, christmas: true });
  assert.deepStrictEqual(themes.applyChange(current, { key: 'winter', enabled: false }), { ...current, winter: false });
  assert.deepStrictEqual(themes.applyChange(undefined, { key: 'easter', enabled: true }), { ...DEFAULTS, easter: true });
  assert.deepStrictEqual(themes.applyChange({ winter: 'oops' }, { key: 'fall', enabled: true }), { ...DEFAULTS, fall: true });
  assert.deepStrictEqual(current, { ...DEFAULTS, halloween: true }, 'the input is not modified');
});

test('applyChange: { themes: {...} } changes the given known keys only', () => {
  assert.deepStrictEqual(
    themes.applyChange(DEFAULTS, { themes: { summer: true, winter: false, other: true } }),
    { ...DEFAULTS, summer: true, winter: false },
  );
});

test('applyChange refuses unknown themes and non-boolean values', () => {
  badRequest(() => themes.applyChange(DEFAULTS, null), /invalide/);
  badRequest(() => themes.applyChange(DEFAULTS, { key: 'snow', enabled: true }), /inconnu/);
  badRequest(() => themes.applyChange(DEFAULTS, { key: '__proto__', enabled: true }), /inconnu/);
  badRequest(() => themes.applyChange(DEFAULTS, { key: 'winter', enabled: 'true' }), /vrai ou faux/);
  badRequest(() => themes.applyChange(DEFAULTS, { key: 'winter' }), /vrai ou faux/);
  badRequest(() => themes.applyChange(DEFAULTS, { themes: { winter: 1 } }), /Hiver/);
  badRequest(() => themes.applyChange(DEFAULTS, { themes: { snow: true } }), /Aucun thème/);
});

test('autoTheme follows the priority order', () => {
  assert.strictEqual(themes.autoTheme(undefined), 'winter');
  assert.strictEqual(themes.autoTheme({ winter: false }), null);
  assert.strictEqual(themes.autoTheme({ winter: true, christmas: true }), 'christmas');
  assert.strictEqual(themes.autoTheme({ winter: true, christmas: true, halloween: true }), 'halloween');
  assert.strictEqual(themes.autoTheme({ winter: false, spring: true, summer: true }), 'summer');
  assert.strictEqual(themes.autoTheme({ winter: true, easter: true }), 'easter');
});

test('pack.themes goes to the launchers in manifest.json', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'themes-test-'));
  try {
    const pack = { name: 'Test', version: '1.0.0', betaKeyHash: 'x', themes: themes.applyChange(undefined, { key: 'halloween', enabled: true }) };
    fs.writeFileSync(path.join(dir, 'pack.json'), JSON.stringify(pack));
    buildManifest(dir);
    const written = JSON.parse(fs.readFileSync(path.join(dir, 'manifest.json'), 'utf8'));
    assert.deepStrictEqual(written.themes, { ...DEFAULTS, halloween: true });
    assert.strictEqual(written.themes.halloween, true, 'the v1 booleans stay at the top level');
    assert.ok(!('betaKeyHash' in written));
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ---------------------------------------------------------------------------
// v2 (design/THEMES-V2.md)
// ---------------------------------------------------------------------------

const custom = (id, extra = {}) => ({ id, name: `Thème ${id}`, enabled: false, ...extra });

test('v2: order keeps known ids, drops unknowns and duplicates, appends missing built-ins then customs', () => {
  const clean = themes.sanitize({
    order: ['c-b', 'winter', 'nope', 'winter', 'c-zzz', 42, 'halloween', 'c-b'],
    custom: [custom('c-a'), custom('c-b'), custom('c-c')],
  });
  assert.deepStrictEqual(clean.order, ['c-b', 'winter', 'halloween', 'christmas', 'easter', 'fall', 'summer', 'spring', 'c-a', 'c-c']);
  assert.deepStrictEqual(themes.sanitize({ order: 'winter' }).order, ORDER);
  assert.deepStrictEqual(themes.mergeOrder(['spring'], []), ['spring', 'halloween', 'christmas', 'easter', 'winter', 'fall', 'summer']);
});

test('v2: custom themes with an invalid, duplicate or built-in id are dropped', () => {
  const clean = themes.sanitize({
    custom: [custom('c-ok'), custom('c-ok'), custom('winter'), custom('C-UP'), custom('c-'), custom(`c-${'x'.repeat(41)}`), custom('c-a_b'), { name: 'sans id' }, null, 'c-str', custom('c-x-1')],
  });
  assert.deepStrictEqual(clean.custom.map((t) => t.id), ['c-ok', 'c-x-1']);
  assert.ok(themes.ID_RE.test(`c-${'x'.repeat(40)}`));
});

test('v2: custom theme fields are clamped or defaulted', () => {
  const [theme] = themes.sanitize({
    custom: [{ id: 'c-t', name: '   ', enabled: 'yes', accent: '#2F6FDB', tint: 'blue', tintStrength: 7, layers: 'nope' }],
  }).custom;
  assert.deepStrictEqual(theme, { id: 'c-t', name: 'c-t', enabled: false, accent: '#2f6fdb', tintStrength: 1, layers: [] });
  const [named] = themes.sanitize({ custom: [{ id: 'c-n', name: `  ${'N'.repeat(60)} `, enabled: true, tintStrength: -1 }] }).custom;
  assert.strictEqual(named.name.length, 40);
  assert.strictEqual(named.enabled, true);
  assert.strictEqual(named.tintStrength, 0);
  assert.strictEqual(themes.sanitize({ custom: [{ id: 'c-d' }] }).custom[0].tintStrength, 0.3);
});

test('v2: particle layers are clamped, unknown types/kinds dropped, max 8 layers', () => {
  const layers = [
    { type: 'particles', kind: 'confetti', colors: ['#FFFFFF', 'red', '#123456', '#1', '#aaaaaa', '#bbbbbb', '#cccccc', '#dddddd', '#eeeeee'], count: 999.6, size: [200, 1], speed: -2, wind: 5, direction: 'sideways', spin: 1, sway: 2, opacity: 0 },
    { type: 'particles', kind: 'lasers' },
    { type: 'sparkle-rain' },
    { type: 'particles', kind: 'snow' },
  ];
  const [theme] = themes.sanitize({ custom: [{ id: 'c-l', name: 'L', layers }] }).custom;
  assert.strictEqual(theme.layers.length, 2);
  assert.deepStrictEqual(theme.layers[0], {
    type: 'particles', kind: 'confetti', colors: ['#ffffff', '#123456', '#aaaaaa', '#bbbbbb', '#cccccc', '#dddddd'],
    count: 300, size: [2, 96], speed: 0, wind: 1, direction: 'down', spin: false, sway: 1, opacity: 0.05,
  });
  assert.deepStrictEqual(theme.layers[1], { type: 'particles', kind: 'snow', colors: [], ...themes.PARTICLE_DEFAULTS });
  const many = Array.from({ length: 12 }, () => ({ type: 'moon' }));
  assert.strictEqual(themes.sanitize({ custom: [{ id: 'c-m', name: 'M', layers: many }] }).custom[0].layers.length, 8);
});

test('v2: overlay layers (garland, fog, glow, moon, aurora)', () => {
  const layers = [
    { type: 'garland', colors: ['#2f6fdb', 'x'] },
    { type: 'fog', color: 'purple', opacity: 3 },
    { type: 'glow', corner: 'bottom', color: '#FFD27A', rays: true },
    { type: 'moon', extra: 1 },
    { type: 'aurora' },
  ];
  assert.deepStrictEqual(themes.sanitize({ custom: [{ id: 'c-o', name: 'O', layers }] }).custom[0].layers, [
    { type: 'garland', colors: ['#2f6fdb'] },
    { type: 'fog', color: '#ffffff', opacity: 1 },
    { type: 'glow', corner: 'top-right', color: '#ffd27a', rays: true },
    { type: 'moon' },
    { type: 'aurora', colors: [] },
  ]);
});

test('v2: image layers need a theme-assets/<sha256>.<png|webp|jpg> path', () => {
  const ok = [IMG, IMG2, `theme-assets/${'0'.repeat(64)}.jpg`];
  const bad = [
    `theme-assets/${'a'.repeat(63)}.png`, `theme-assets/${'A'.repeat(64)}.png`, `theme-assets/${'a'.repeat(64)}.gif`,
    `theme-assets/${'a'.repeat(64)}.jpeg`, `/theme-assets/${'a'.repeat(64)}.png`, `files/${'a'.repeat(64)}.png`,
    `theme-assets/../${'a'.repeat(61)}.png`, `https://x/theme-assets/${'a'.repeat(64)}.png`, `${IMG}?x`, '', undefined,
  ];
  for (const image of ok) assert.ok(themes.sanitizeLayer({ type: 'particles', kind: 'image', image }), image);
  for (const image of bad) assert.strictEqual(themes.sanitizeLayer({ type: 'particles', kind: 'image', image }), null, String(image));
  const layer = themes.sanitizeLayer({ type: 'particles', kind: 'image', image: IMG, emoji: '🎃', colors: ['#ffffff'] });
  assert.strictEqual(layer.emoji, '🎃');
  assert.ok(!('colors' in layer), 'image layers have no colours');
  assert.ok(!('image' in themes.sanitizeLayer({ type: 'particles', kind: 'snow', image: IMG })));
});

test('v2: active theme = first enabled id of the order (built-in or custom)', () => {
  const data = { winter: true, christmas: true, custom: [custom('c-a', { enabled: true }), custom('c-b')] };
  assert.strictEqual(themes.activeTheme(data), 'christmas');
  assert.strictEqual(themes.activeTheme({ ...data, order: ['c-b', 'c-a', 'winter'] }), 'c-a');
  assert.strictEqual(themes.activeTheme({ ...data, order: ['c-b', 'winter'] }), 'winter');
  assert.strictEqual(themes.activeTheme({ winter: false, custom: [custom('c-b')] }), null);
  assert.strictEqual(themes.activeTheme({ winter: false, custom: [custom('c-a', { enabled: true })] }), 'c-a', 'appended after the built-ins');
});

test('applyChange v2: { key, enabled } works for custom themes too', () => {
  const current = { custom: [custom('c-a')] };
  const next = themes.applyChange(current, { key: 'c-a', enabled: true });
  assert.strictEqual(next.custom[0].enabled, true);
  assert.strictEqual(next.winter, true);
  badRequest(() => themes.applyChange(current, { key: 'c-zz', enabled: true }), /inconnu/);
});

test('applyChange v2: { order } merges with the contract rule', () => {
  const current = { custom: [custom('c-a'), custom('c-b')] };
  assert.deepStrictEqual(themes.applyChange(current, { order: ['c-b', 'spring', 'bogus'] }).order,
    ['c-b', 'spring', 'halloween', 'christmas', 'easter', 'winter', 'fall', 'summer', 'c-a']);
  badRequest(() => themes.applyChange(current, { order: 'c-b' }), /liste/);
});

test('applyChange v2: whole object replaces custom (strict) and keeps the v1 booleans', () => {
  const next = themes.applyChange(DEFAULTS, {
    christmas: true, order: ['c-new'],
    custom: [{ id: 'c-new', name: 'Nouveau', enabled: true, layers: [{ type: 'particles', kind: 'confetti' }] }],
  });
  assert.strictEqual(next.christmas, true);
  assert.strictEqual(next.winter, true);
  assert.strictEqual(next.order[0], 'c-new');
  assert.strictEqual(themes.activeTheme(next), 'c-new');
  badRequest(() => themes.applyChange(DEFAULTS, { custom: [custom('c-a'), custom('c-a')] }), /double/);
  badRequest(() => themes.applyChange(DEFAULTS, { custom: [custom('bad id')] }), /Identifiant/);
  badRequest(() => themes.applyChange(DEFAULTS, { custom: [custom('c-a', { layers: [{ type: 'lasers' }] })] }), /Calque 1/);
  badRequest(() => themes.applyChange(DEFAULTS, { custom: [custom('c-a', { layers: [{ type: 'particles', kind: 'image', image: 'x.png' }] })] }), /image/);
  badRequest(() => themes.applyChange(DEFAULTS, { custom: {} }), /liste/);
  badRequest(() => themes.applyChange(DEFAULTS, {}), /Aucun thème/);
});

test('upsertCustom: creates (id from the name, off, first in the order) then updates in place', () => {
  const created = themes.upsertCustom(DEFAULTS, { name: 'Saint-Jean Baptiste', accent: '#2f6fdb', layers: [{ type: 'moon' }] });
  assert.strictEqual(created.theme.id, 'c-saint-jean-baptiste');
  assert.strictEqual(created.theme.enabled, false);
  assert.strictEqual(created.themes.order[0], 'c-saint-jean-baptiste');
  const again = themes.upsertCustom(created.themes, { name: 'Saint-Jean Baptiste' });
  assert.strictEqual(again.theme.id, 'c-saint-jean-baptiste-2');
  const enabled = themes.applyChange(again.themes, { key: 'c-saint-jean-baptiste', enabled: true });
  const moved = themes.applyChange(enabled, { order: ['winter'] });
  const updated = themes.upsertCustom(moved, { id: 'c-saint-jean-baptiste', name: 'Fête', layers: [] });
  assert.strictEqual(updated.theme.name, 'Fête');
  assert.strictEqual(updated.theme.enabled, true, 'enabled is kept when not given');
  assert.deepStrictEqual(updated.themes.order, moved.order, 'the order is kept on update');
  assert.strictEqual(updated.themes.custom.length, 2);
  assert.strictEqual(themes.upsertCustom(DEFAULTS, { name: 'Été indien' }).theme.id, 'c-ete-indien');
  assert.strictEqual(themes.upsertCustom(DEFAULTS, { name: '🎃🎃' }).theme.id, 'c-theme');
});

test('upsertCustom refuses bad themes', () => {
  badRequest(() => themes.upsertCustom(DEFAULTS, null), /invalide/);
  badRequest(() => themes.upsertCustom(DEFAULTS, { name: '' }), /nom/);
  badRequest(() => themes.upsertCustom(DEFAULTS, { name: 'x'.repeat(41) }), /trop long/);
  badRequest(() => themes.upsertCustom(DEFAULTS, { id: 'winter', name: 'x' }), /Dupliquer/);
  badRequest(() => themes.upsertCustom(DEFAULTS, { id: 'nope', name: 'x' }), /Identifiant/);
  badRequest(() => themes.upsertCustom(DEFAULTS, { name: 'x', accent: 'blue' }), /accent/);
  badRequest(() => themes.upsertCustom(DEFAULTS, { name: 'x', layers: Array.from({ length: 9 }, () => ({ type: 'moon' })) }), /8 calques/);
  badRequest(() => themes.upsertCustom(DEFAULTS, { name: 'x', layers: [{ type: 'particles', kind: 'image', image: IMG }] }, { hasImage: () => false }), /introuvable/);
  assert.ok(themes.upsertCustom(DEFAULTS, { name: 'x', layers: [{ type: 'particles', kind: 'image', image: IMG }] }, { hasImage: () => true }));
});

test('removeCustom removes the theme and its place in the order', () => {
  const { themes: withOne } = themes.upsertCustom(DEFAULTS, { name: 'A' });
  const removed = themes.removeCustom(withOne, 'c-a');
  assert.deepStrictEqual(removed, DEFAULTS);
  assert.throws(() => themes.removeCustom(withOne, 'c-zz'), (err) => err.status === 404);
  badRequest(() => themes.removeCustom(withOne, 'winter'), /intégrés/);
});

test('usedAssets lists the images used by custom themes', () => {
  const data = { custom: [
    custom('c-a', { layers: [{ type: 'particles', kind: 'image', image: IMG }, { type: 'particles', kind: 'image', image: IMG }] }),
    custom('c-b', { layers: [{ type: 'particles', kind: 'image', image: IMG }, { type: 'particles', kind: 'image', image: IMG2 }] }),
  ] };
  const used = themes.usedAssets(data);
  assert.deepStrictEqual(used.get(IMG), ['Thème c-a', 'Thème c-b']);
  assert.deepStrictEqual(used.get(IMG2), ['Thème c-b']);
  assert.strictEqual(used.size, 2);
});

test('upload helpers: magic bytes, size limit, sha256 name', () => {
  const png = Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), Buffer.alloc(20, 1)]);
  const jpg = Buffer.concat([Buffer.from([0xff, 0xd8, 0xff, 0xe0]), Buffer.alloc(20, 2)]);
  const webp = Buffer.concat([Buffer.from('RIFF'), Buffer.from([1, 0, 0, 0]), Buffer.from('WEBPVP8 '), Buffer.alloc(10)]);
  assert.strictEqual(themes.detectImage(png), 'png');
  assert.strictEqual(themes.detectImage(jpg), 'jpg');
  assert.strictEqual(themes.detectImage(webp), 'webp');
  for (const bad of [Buffer.from('GIF89a-------'), Buffer.from('<svg xmlns="x"/>'), Buffer.from('RIFF0000WAVEfmt '), Buffer.alloc(4), 'png']) {
    assert.strictEqual(themes.detectImage(bad), null);
  }
  const asset = themes.checkAsset(png);
  const sha = require('crypto').createHash('sha256').update(png).digest('hex');
  assert.deepStrictEqual(asset, { name: `${sha}.png`, path: `theme-assets/${sha}.png`, type: 'image/png' });
  assert.ok(themes.IMAGE_RE.test(asset.path));
  assert.strictEqual(themes.checkAsset(webp).type, 'image/webp');
  assert.strictEqual(themes.checkAsset(jpg).name.endsWith('.jpg'), true);
  badRequest(() => themes.checkAsset(Buffer.from('<svg onload="x"></svg>')), /PNG, WebP ou JPEG/);
  badRequest(() => themes.checkAsset(Buffer.alloc(0)), /vide/);
  const big = Buffer.concat([png, Buffer.alloc(themes.MAX_ASSET_SIZE)]);
  assert.throws(() => themes.checkAsset(big), (err) => err.status === 413);
  assert.ok(themes.checkAsset(Buffer.concat([png, Buffer.alloc(themes.MAX_ASSET_SIZE - png.length)])));
  assert.strictEqual(themes.assetFileName(IMG), `${'a'.repeat(64)}.png`);
  assert.strictEqual(themes.assetFileName('theme-assets/../pack.json'), null);
});

test('the « Thèmes spéciaux » permission exists (the owner gets every permission)', () => {
  assert.strictEqual(PERMISSIONS.themes, 'Thèmes spéciaux');
});

(async () => {
  let failed = 0;
  for (const [name, fn] of tests) {
    try {
      await fn();
      console.log(`ok   ${name}`);
    } catch (err) {
      failed += 1;
      console.log(`FAIL ${name}\n${err.stack}`);
    }
  }
  console.log(`\n${tests.length - failed}/${tests.length} tests réussis`);
  process.exit(failed ? 1 : 0);
})();
