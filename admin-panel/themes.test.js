// Unit tests for themes.js (no dependencies):  node admin-panel/themes.test.js
const assert = require('assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const themes = require('./themes');
const { buildManifest } = require('../tools/build-manifest');
const { PERMISSIONS } = require('./accounts');

const DEFAULTS = { winter: true, christmas: false, easter: false, spring: false, summer: false, fall: false, halloween: false };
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
  assert.deepStrictEqual(Object.keys(clean), themes.KEYS);
  assert.deepStrictEqual(themes.sanitize({ winter: false }), { ...DEFAULTS, winter: false });
  const all = Object.fromEntries(themes.KEYS.map((k) => [k, true]));
  assert.deepStrictEqual(themes.sanitize(all), all);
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
    assert.ok(!('betaKeyHash' in written));
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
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
