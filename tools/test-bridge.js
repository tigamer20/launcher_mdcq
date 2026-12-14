#!/usr/bin/env node
// Tests for src/main/bridge.js (the Electron -> Rust launcher migration), without Electron or the network.
// Usage: node tools/test-bridge.js
const assert = require('assert/strict');
const crypto = require('crypto');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { spawn } = require('child_process');
const bridge = require('../src/main/bridge');

const tests = [];
const test = (name, fn) => tests.push({ name, fn });

const created = [];
const tmpDir = () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'atm-bridge-test-'));
  created.push(dir);
  return dir;
};
const sha256 = (data) => crypto.createHash('sha256').update(data).digest('hex');
const asset = (name, size = 10) => ({ name, size, browser_download_url: `https://example.test/dl/${name}` });
const release = (tag, names, extra = {}) => ({ tag_name: tag, draft: false, prerelease: tag.endsWith('-dev'), assets: names.map((n) => asset(n)), ...extra });
const BOTH = ['atm-launcher-windows.exe', 'atm-launcher-windows.exe.sha256', 'atm-launcher-linux', 'atm-launcher-linux.sha256'];

// A fake "Rust binary": runs a small Node script, so spawn() behaves like the real thing.
function fakeBinary(dir, body) {
  const script = path.join(dir, `fake-${crypto.randomBytes(4).toString('hex')}.js`);
  fs.writeFileSync(script, body);
  return (bin, args, opts) => spawn(process.execPath, [script, bin, ...args], opts);
}

// ---------------------------------------------------------------------------

test('assetName per OS', () => {
  assert.equal(bridge.assetName('win32'), 'atm-launcher-windows.exe');
  assert.equal(bridge.assetName('linux'), 'atm-launcher-linux');
  assert.equal(bridge.assetName('darwin'), null);
});

test('candidateTags', () => {
  assert.deepEqual(bridge.candidateTags('2.0.0'), ['v2.0.0', 'v2.0.0-dev']);
  assert.deepEqual(bridge.candidateTags('2.0.0-dev'), ['v2.0.0-dev']);
  assert.deepEqual(bridge.candidateTags('v2.1.0'), ['v2.1.0', 'v2.1.0-dev']);
});

test('pickRelease: exact tag, platform asset and checksum', () => {
  const releases = [release('v2.0.0-dev', BOTH), release('v2.0.0', BOTH)];
  const win = bridge.pickRelease(releases, '2.0.0', 'win32');
  assert.equal(win.release.tag_name, 'v2.0.0');
  assert.equal(win.binary.name, 'atm-launcher-windows.exe');
  assert.equal(win.checksum.name, 'atm-launcher-windows.exe.sha256');
  assert.equal(bridge.pickRelease(releases, '2.0.0-dev', 'linux').release.tag_name, 'v2.0.0-dev');
  assert.equal(bridge.pickRelease(releases, '2.0.0', 'darwin'), null);
});

test('pickRelease: falls back to the -dev release, skips drafts, needs the .sha256', () => {
  assert.equal(bridge.pickRelease([release('v2.0.0-dev', BOTH)], '2.0.0', 'linux').release.tag_name, 'v2.0.0-dev');
  assert.equal(bridge.pickRelease([release('v2.0.0', BOTH, { draft: true })], '2.0.0', 'linux'), null);
  assert.equal(bridge.pickRelease([release('v2.0.0', ['atm-launcher-linux'])], '2.0.0', 'linux'), null);
  // official release without the Rust asset, beta with it: the beta is used
  const mixed = [release('v2.0.0', ['app-update.json']), release('v2.0.0-dev', BOTH)];
  assert.equal(bridge.pickRelease(mixed, '2.0.0', 'win32').release.tag_name, 'v2.0.0-dev');
  assert.equal(bridge.pickRelease([release('v1.9.0', BOTH)], '2.0.0', 'win32'), null);
  assert.equal(bridge.pickRelease(null, '2.0.0', 'win32'), null);
  assert.equal(bridge.pickRelease([null, {}], '2.0.0', 'win32'), null);
});

test('parseSha256', () => {
  const hex = 'a'.repeat(64);
  assert.equal(bridge.parseSha256(`${hex}  atm-launcher-linux\n`, 'atm-launcher-linux'), hex);
  assert.equal(bridge.parseSha256(`${'AB'.repeat(32)} *atm-launcher-linux\r\n`, 'atm-launcher-linux'), 'ab'.repeat(32));
  assert.equal(bridge.parseSha256(`\n${hex}\n`, 'atm-launcher-linux'), hex);
  assert.throws(() => bridge.parseSha256(`${hex}  other-file`, 'atm-launcher-linux'), /autre fichier/);
  assert.throws(() => bridge.parseSha256('xyz  atm-launcher-linux', 'atm-launcher-linux'), /illisible/);
  assert.throws(() => bridge.parseSha256(`${hex}0  atm-launcher-linux`, 'atm-launcher-linux'), /illisible/);
  assert.throws(() => bridge.parseSha256('', 'x'), /illisible/);
});

test('shouldMigrate', () => {
  const base = { platform: 'win32', isPackaged: true, env: {}, settings: {}, now: 10_000_000 };
  assert.equal(bridge.shouldMigrate(base).ok, true);
  assert.equal(bridge.shouldMigrate({ ...base, isPackaged: false }).ok, false);
  assert.equal(bridge.shouldMigrate({ ...base, isPackaged: false, env: { ATM_FORCE_BRIDGE: '1' } }).ok, true);
  assert.equal(bridge.shouldMigrate({ ...base, platform: 'darwin' }).ok, false);
  assert.equal(bridge.shouldMigrate({ ...base, isOldApp: true }).ok, false);
  assert.equal(bridge.shouldMigrate({ ...base, platform: 'linux' }).ok, false);
  assert.equal(bridge.shouldMigrate({ ...base, platform: 'linux', env: { APPIMAGE: '/x/ATM.AppImage' } }).ok, true);
  // at most once per hour after a failure
  const failed = (ago) => ({ ...base, settings: { rustMigrationFailedAt: base.now - ago } });
  assert.equal(bridge.shouldMigrate(failed(5 * 60_000)).ok, false);
  assert.equal(bridge.shouldMigrate(failed(bridge.RETRY_AFTER_MS + 1)).ok, true);
  assert.equal(bridge.shouldMigrate(failed(-60_000)).ok, true); // clock went back: don't block forever
  assert.equal(bridge.shouldMigrate({ ...base, settings: { rustMigrationFailedAt: null } }).ok, true);
});

test('swapWindows: replaces the exe and keeps the old one as .old', () => {
  const dir = tmpDir();
  const exe = path.join(dir, 'ATM Launcher.exe');
  const rust = path.join(dir, 'rust.exe');
  fs.writeFileSync(exe, 'electron');
  fs.writeFileSync(rust, 'rust');
  fs.writeFileSync(`${exe}.old`, 'leftover of an earlier attempt');
  const swap = bridge.swapWindows({ execPath: exe, newBinary: rust });
  assert.equal(swap.target, exe);
  assert.equal(fs.readFileSync(exe, 'utf8'), 'rust');
  assert.equal(fs.readFileSync(`${exe}.old`, 'utf8'), 'electron');
  assert.equal(fs.readFileSync(rust, 'utf8'), 'rust'); // the download stays (the Rust side cleans it)
  swap.rollback();
  assert.equal(fs.readFileSync(exe, 'utf8'), 'electron');
  assert.equal(fs.existsSync(`${exe}.old`), false);
});

test('swapWindows: copy failure renames back and throws', () => {
  const dir = tmpDir();
  const exe = path.join(dir, 'ATM Launcher.exe');
  fs.writeFileSync(exe, 'electron');
  const failingFs = { ...fs, copyFileSync: () => { throw new Error('disk full'); } };
  assert.throws(() => bridge.swapWindows({ execPath: exe, newBinary: path.join(dir, 'missing'), fsImpl: failingFs }), /disk full/);
  assert.equal(fs.readFileSync(exe, 'utf8'), 'electron');
  assert.equal(fs.existsSync(`${exe}.old`), false);
  // missing download: real copyFileSync fails the same way
  assert.throws(() => bridge.swapWindows({ execPath: exe, newBinary: path.join(dir, 'missing') }));
  assert.equal(fs.readFileSync(exe, 'utf8'), 'electron');
});

test('swapWindows: rename failure changes nothing', () => {
  const dir = tmpDir();
  const exe = path.join(dir, 'ATM Launcher.exe');
  assert.throws(() => bridge.swapWindows({ execPath: exe, newBinary: exe })); // exe doesn't exist
  assert.deepEqual(fs.readdirSync(dir), []);
});

test('swapLinux: atomic replace of the AppImage, executable', () => {
  const dir = tmpDir();
  const appImage = path.join(dir, 'ATM-Launcher.AppImage');
  const rust = path.join(dir, 'rust-migration', 'atm-launcher-linux');
  fs.mkdirSync(path.dirname(rust));
  fs.writeFileSync(appImage, 'electron appimage', { mode: 0o755 });
  fs.writeFileSync(rust, 'rust elf', { mode: 0o644 });
  const swap = bridge.swapLinux({ appImage, newBinary: rust, pid: 42 });
  assert.equal(swap.target, appImage);
  assert.equal(swap.rollback, null);
  assert.equal(fs.readFileSync(appImage, 'utf8'), 'rust elf');
  if (process.platform !== 'win32') assert.equal(fs.statSync(appImage).mode & 0o777, 0o755); // no mode bits on Windows
  assert.deepEqual(fs.readdirSync(dir).sort(), ['ATM-Launcher.AppImage', 'rust-migration']);
});

test('swapLinux: failures leave the AppImage untouched and no temp file', () => {
  const dir = tmpDir();
  const appImage = path.join(dir, 'ATM-Launcher.AppImage');
  fs.writeFileSync(appImage, 'electron appimage');
  assert.throws(() => bridge.swapLinux({ appImage: undefined, newBinary: appImage }), /AppImage/);
  const failingFs = { ...fs, renameSync: () => { throw new Error('EXDEV'); } };
  const rust = path.join(dir, 'rust');
  fs.writeFileSync(rust, 'rust');
  assert.throws(() => bridge.swapLinux({ appImage, newBinary: rust, fsImpl: failingFs }), /EXDEV/);
  assert.equal(fs.readFileSync(appImage, 'utf8'), 'electron appimage');
  assert.deepEqual(fs.readdirSync(dir).sort(), ['ATM-Launcher.AppImage', 'rust']);
});

test('importAccount: sends one JSON line on stdin with --import-account', async () => {
  const dir = tmpDir();
  const out = path.join(dir, 'received.json');
  const spawnImpl = fakeBinary(
    dir,
    `let s='';process.stdin.on('data',d=>s+=d).on('end',()=>{require('fs').writeFileSync(${JSON.stringify(out)},JSON.stringify({args:process.argv.slice(3),stdin:s}));process.exit(0)})`,
  );
  await bridge.importAccount('/fake/bin', { name: 'Steve', uuid: 'abc', loginAt: 123, refreshToken: 'tok', plain: true }, { spawnImpl });
  const got = JSON.parse(fs.readFileSync(out, 'utf8'));
  assert.deepEqual(got.args, ['--import-account']);
  assert.ok(got.stdin.endsWith('\n'));
  assert.deepEqual(JSON.parse(got.stdin), { name: 'Steve', uuid: 'abc', loginAt: 123, refreshToken: 'tok' });
  // no loginAt (accounts saved before it existed): sent as null
  await bridge.importAccount('/fake/bin', { name: 'S', uuid: 'u', refreshToken: 't' }, { spawnImpl });
  assert.equal(JSON.parse(JSON.parse(fs.readFileSync(out, 'utf8')).stdin).loginAt, null);
});

test('importAccount: non-zero exit, timeout and spawn error reject', async () => {
  const dir = tmpDir();
  const acc = { name: 'S', uuid: 'u', refreshToken: 't' };
  const failing = fakeBinary(dir, `process.stderr.write('bad json');process.exit(3)`);
  await assert.rejects(bridge.importAccount('/b', acc, { spawnImpl: failing }), /code 3.*bad json/);
  const hanging = fakeBinary(dir, `setTimeout(()=>{},60000)`);
  const started = Date.now();
  await assert.rejects(bridge.importAccount('/b', acc, { spawnImpl: hanging, timeoutMs: 300 }), /ne répond pas/);
  assert.ok(Date.now() - started < 5000);
  await assert.rejects(bridge.importAccount(path.join(dir, 'does-not-exist'), acc), /ENOENT/);
});

// ---------------------------------------------------------------------------
// migrateCore with a fake GitHub, a fake download and a fake Rust binary
// ---------------------------------------------------------------------------

function fakeWorld({ platform = 'win32', binaryData = 'RUST BINARY', checksumFor = null, version = '2.0.0', importExit = 0, startFails = false } = {}) {
  const dir = tmpDir();
  const name = bridge.assetName(platform);
  const sums = sha256(checksumFor ?? binaryData);
  const releases = {
    [`v${version}`]: release(`v${version}`, [name, `${name}.sha256`, 'app-update.json']),
  };
  const texts = { [`https://example.test/dl/${name}.sha256`]: `${sums}  ${name}\n` };
  const calls = { github: [], download: 0, spawned: [], log: [], sent: [] };
  const installDir = path.join(dir, 'install');
  fs.mkdirSync(installDir);
  const execPath = path.join(installDir, 'ATM Launcher.exe');
  const appImage = path.join(installDir, 'ATM-Launcher.AppImage');
  fs.writeFileSync(platform === 'win32' ? execPath : appImage, 'ELECTRON');
  const importOut = path.join(dir, 'import.json');
  const importer = fakeBinary(dir, `let s='';process.stdin.on('data',d=>s+=d).on('end',()=>{require('fs').writeFileSync(${JSON.stringify(importOut)},s);process.exit(${importExit})})`);
  const ctx = {
    platform,
    version,
    repo: 'owner/repo',
    userData: path.join(dir, 'userData'),
    execPath,
    env: platform === 'linux' ? { APPIMAGE: appImage } : {},
    githubApi: 'https://api.test',
    github: async (url) => {
      calls.github.push(url);
      const tag = /\/releases\/tags\/(.+)$/.exec(url)?.[1];
      if (tag) {
        if (!releases[tag]) throw new Error('GitHub HTTP 404');
        return { json: async () => releases[tag] };
      }
      if (url in texts) return { text: async () => texts[url] };
      throw new Error(`unexpected ${url}`);
    },
    download: async (tasks, onProgress) => {
      calls.download++;
      for (const t of tasks) {
        fs.mkdirSync(path.dirname(t.dest), { recursive: true });
        fs.writeFileSync(t.dest, binaryData);
        onProgress({ phase: 'downloading', bytesDone: 1, bytesTotal: 1 });
      }
    },
    sha256File: async (file) => sha256(fs.readFileSync(file)),
    loadAccount: () => ({ name: 'Steve', uuid: 'abc', loginAt: 1, refreshToken: 'secret' }),
    spawnImpl: (bin, args, opts) => {
      if (args[0] === '--import-account') return importer(bin, args, opts);
      calls.spawned.push({ bin, args, opts, content: fs.readFileSync(bin, 'utf8') });
      if (startFails) return spawn(path.join(dir, 'nope'), [], opts); // emits 'error' (ENOENT)
      return spawn(process.execPath, ['-e', ''], { stdio: 'ignore' });
    },
    send: (s) => calls.sent.push(s),
    log: (m) => calls.log.push(m),
  };
  return { dir, ctx, calls, execPath, appImage, importOut, name };
}

test('migrateCore (Windows): download, verify, import, swap, start --migrated', async () => {
  const w = fakeWorld();
  const result = await bridge.migrateCore(w.ctx);
  assert.equal(result.target, w.execPath);
  assert.equal(fs.readFileSync(w.execPath, 'utf8'), 'RUST BINARY');
  assert.equal(fs.readFileSync(`${w.execPath}.old`, 'utf8'), 'ELECTRON');
  assert.ok(fs.existsSync(path.join(w.ctx.userData, 'rust-migration', 'atm-launcher-windows.exe')));
  assert.deepEqual(JSON.parse(fs.readFileSync(w.importOut, 'utf8')), { name: 'Steve', uuid: 'abc', loginAt: 1, refreshToken: 'secret' });
  assert.equal(w.calls.spawned.length, 1);
  assert.deepEqual(w.calls.spawned[0].args, ['--migrated']);
  assert.equal(w.calls.spawned[0].opts.detached, true);
  assert.equal(w.calls.spawned[0].opts.windowsHide, false);
  assert.equal(w.calls.spawned[0].opts.stdio, 'ignore');
  assert.equal(w.calls.spawned[0].content, 'RUST BINARY');
  assert.equal(w.calls.github[0], 'https://api.test/repos/owner/repo/releases/tags/v2.0.0');
  assert.deepEqual([...new Set(w.calls.sent.map((s) => s.phase))], ['preparing', 'downloading', 'installing', 'restarting']);
});

test('migrateCore (Linux): replaces the AppImage, uses the -dev release when the official one is missing', async () => {
  const w = fakeWorld({ platform: 'linux', version: '2.0.0-dev' });
  w.ctx.version = '2.0.0'; // running "2.0.0" but only v2.0.0-dev exists in the fake GitHub
  await bridge.migrateCore(w.ctx);
  assert.equal(fs.readFileSync(w.appImage, 'utf8'), 'RUST BINARY');
  if (process.platform !== 'win32') assert.equal(fs.statSync(w.appImage).mode & 0o777, 0o755); // no mode bits on Windows
  assert.equal(w.calls.spawned[0].bin, w.appImage);
  assert.deepEqual(w.calls.github.slice(0, 2), [
    'https://api.test/repos/owner/repo/releases/tags/v2.0.0',
    'https://api.test/repos/owner/repo/releases/tags/v2.0.0-dev',
  ]);
});

test('migrateCore: wrong SHA-256 retries once, then fails with the install untouched', async () => {
  const w = fakeWorld({ checksumFor: 'something else' });
  await assert.rejects(bridge.migrateCore(w.ctx), /corrompu/);
  assert.equal(w.calls.download, 2);
  assert.equal(fs.readFileSync(w.execPath, 'utf8'), 'ELECTRON');
  assert.equal(fs.existsSync(`${w.execPath}.old`), false);
  assert.equal(w.calls.spawned.length, 0);
});

test('migrateCore: no release / no asset fails before downloading', async () => {
  const w = fakeWorld({ version: '2.0.0' });
  w.ctx.version = '3.0.0';
  await assert.rejects(bridge.migrateCore(w.ctx), /introuvable/);
  assert.equal(w.calls.download, 0);
  const mac = fakeWorld();
  mac.ctx.platform = 'darwin';
  await assert.rejects(bridge.migrateCore(mac.ctx), /darwin/);
});

test('migrateCore: failed account import still migrates (logged)', async () => {
  const w = fakeWorld({ importExit: 2 });
  await bridge.migrateCore(w.ctx);
  assert.equal(fs.readFileSync(w.execPath, 'utf8'), 'RUST BINARY');
  assert.ok(w.calls.log.some((m) => /account import failed/.test(m)));
});

test('migrateCore: no account skips the import', async () => {
  const w = fakeWorld();
  w.ctx.loadAccount = () => null;
  await bridge.migrateCore(w.ctx);
  assert.equal(fs.existsSync(w.importOut), false);
  assert.ok(w.calls.log.includes('no saved account'));
});

test('migrateCore (Windows): Rust launcher that cannot start is rolled back', async () => {
  const w = fakeWorld({ startFails: true });
  await assert.rejects(bridge.migrateCore(w.ctx), /ENOENT/);
  assert.equal(fs.readFileSync(w.execPath, 'utf8'), 'ELECTRON');
  assert.equal(fs.existsSync(`${w.execPath}.old`), false);
  assert.ok(w.calls.log.includes('rolled back'));
});

test('migrateCore (Windows): refuses to replace anything but "ATM Launcher.exe" (dev electron.exe)', async () => {
  const w = fakeWorld();
  const electronExe = path.join(path.dirname(w.execPath), 'electron.exe');
  fs.renameSync(w.execPath, electronExe);
  w.ctx.execPath = electronExe;
  await assert.rejects(bridge.migrateCore(w.ctx), /ATM Launcher\.exe/);
  assert.equal(fs.readFileSync(electronExe, 'utf8'), 'ELECTRON');
  assert.equal(w.calls.download, 0);
});

test('migrateCore (Linux): not an AppImage aborts at the swap', async () => {
  const w = fakeWorld({ platform: 'linux' });
  w.ctx.env = {};
  await assert.rejects(bridge.migrateCore(w.ctx), /AppImage/);
  assert.equal(fs.readFileSync(w.appImage, 'utf8'), 'ELECTRON');
  assert.equal(w.calls.spawned.length, 0);
});

// ---------------------------------------------------------------------------

(async () => {
  let failed = 0;
  for (const { name, fn } of tests) {
    try {
      await fn();
      console.log(`ok   ${name}`);
    } catch (err) {
      failed++;
      console.log(`FAIL ${name}\n     ${err.stack}`);
    }
  }
  for (const dir of created) fs.rmSync(dir, { recursive: true, force: true });
  console.log(`\n${tests.length - failed}/${tests.length} tests passed`);
  process.exit(failed ? 1 : 0);
})();
