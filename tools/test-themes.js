#!/usr/bin/env node
// Tests for src/renderer/themes-core.js (special themes: what the admin turned on, what the player sees), without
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

test('missing themes field: winter only (old data)', () => {
  for (const raw of [undefined, null, 'oui', 3, [], [true]]) assert.deepEqual(core.sanitizeThemes(raw), only('winter'));
});

test('missing keys get their default, unknown keys are ignored', () => {
  assert.deepEqual(core.sanitizeThemes({ halloween: true, pirate: true }), only('winter', 'halloween'));
  assert.deepEqual(core.sanitizeThemes({ winter: false }), only());
  assert.equal('pirate' in core.sanitizeThemes({ pirate: true }), false);
});

test('non-boolean values get the default for that key', () => {
  assert.deepEqual(core.sanitizeThemes({ winter: 'false', christmas: 1, easter: 'true', spring: null, summer: {}, fall: true }), only('winter', 'fall'));
  assert.deepEqual(core.sanitizeThemes({ winter: 0 }), only('winter'));
});

test('enabled themes come in priority order', () => {
  assert.deepEqual(core.enabledThemes(only('spring', 'winter', 'halloween', 'christmas')), ['halloween', 'christmas', 'winter', 'spring']);
  assert.deepEqual(core.enabledThemes(undefined), ['winter']);
  assert.deepEqual(core.enabledThemes(only()), []);
});

test('player choice: specialTheme, then the old winter style', () => {
  assert.equal(core.playerChoice({}), 'auto');
  assert.equal(core.playerChoice(null), 'auto');
  assert.equal(core.playerChoice({ winter: { style: 'winter' } }), 'auto');
  assert.equal(core.playerChoice({ winter: { style: 'base' } }), 'none'); // "Style de base" before themes existed
  assert.equal(core.playerChoice({ winter: { style: 'classic' } }), 'none'); // early Rust builds wrote 'classic'
  assert.equal(core.playerChoice({ specialTheme: 'auto', winter: { style: 'base' } }), 'auto'); // present: wins
  assert.equal(core.playerChoice({ specialTheme: 'fall' }), 'fall');
  assert.equal(core.playerChoice({ specialTheme: 'none' }), 'none');
  assert.equal(core.playerChoice({ specialTheme: 'pirate' }), 'auto');
  assert.equal(core.playerChoice({ specialTheme: 7, winter: { style: 'base' } }), 'auto');
});

test('auto: first enabled theme in priority order', () => {
  assert.equal(core.resolveTheme(only('winter', 'halloween'), 'auto'), 'halloween');
  assert.equal(core.resolveTheme(only('spring', 'summer', 'fall'), 'auto'), 'fall');
  assert.equal(core.resolveTheme(only('easter', 'winter'), 'auto'), 'easter');
  assert.equal(core.resolveTheme(undefined, 'auto'), 'winter');
});

test('a chosen theme the admin turned off falls back to auto', () => {
  assert.equal(core.resolveTheme(only('winter', 'christmas'), 'winter'), 'winter');
  assert.equal(core.resolveTheme(only('winter', 'christmas'), 'summer'), 'christmas');
  assert.equal(core.resolveTheme(only('spring'), 'pirate'), 'spring');
});

test('none, or nothing enabled: the base look', () => {
  assert.equal(core.resolveTheme(only('winter', 'halloween'), 'none'), null);
  assert.equal(core.resolveTheme(only(), 'auto'), null);
  assert.equal(core.resolveTheme(only(), 'winter'), null);
  assert.equal(core.resolveTheme({ winter: false }, 'auto'), null);
});

test('end to end: old settings with "Style de base" keep the base look', () => {
  const settings = { winter: { style: 'base', effects: {}, amount: 1 } };
  assert.equal(core.resolveTheme(only('winter'), core.playerChoice(settings)), null);
});

test('pack.json themes reach the public manifest the launchers read', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'atm-themes-test-'));
  try {
    const themes = only('christmas', 'winter');
    fs.writeFileSync(path.join(dir, 'pack.json'), JSON.stringify({ name: 'Test', version: '1', themes, betaKey: 'secret' }));
    buildManifest(dir);
    const manifest = JSON.parse(fs.readFileSync(path.join(dir, 'manifest.json'), 'utf8'));
    assert.deepEqual(manifest.themes, themes);
    assert.deepEqual(core.sanitizeThemes(manifest.themes), themes);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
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
