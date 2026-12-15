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

// A fake child that just runs Node code.
const nodeChild = (code, opts = {}) => spawn(process.execPath, ['-e', code], { stdio: opts.stdio || 'ignore' });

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

test('candidateTags: only the running version\'s own tag (official never gets the beta)', () => {
  assert.deepEqual(bridge.candidateTags('2.0.0'), ['v2.0.0']);
  assert.deepEqual(bridge.candidateTags('2.0.0-dev'), ['v2.0.0-dev']);
  assert.deepEqual(bridge.candidateTags('v2.1.0'), ['v2.1.0']);
});

test('isRustEra: 2.0.0 and its beta, not before', () => {
  assert.equal(bridge.isRustEra('2.0.0'), true);
  assert.equal(bridge.isRustEra('2.0.0-dev'), true);
  assert.equal(bridge.isRustEra('2.3.1'), true);
  assert.equal(bridge.isRustEra('1.9.9'), false);
  assert.equal(bridge.isRustEra('1.5.0-dev'), false);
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

test('pickRelease: never falls back to the -dev release, skips drafts, needs the .sha256', () => {
  assert.equal(bridge.pickRelease([release('v2.0.0-dev', BOTH)], '2.0.0', 'linux'), null);
  assert.equal(bridge.pickRelease([release('v2.0.0', BOTH, { draft: true })], '2.0.0', 'linux'), null);
  assert.equal(bridge.pickRelease([release('v2.0.0', ['atm-launcher-linux'])], '2.0.0', 'linux'), null);
  // official release without the Rust asset, beta with it: nothing (an official player stays official)
  const mixed = [release('v2.0.0', ['app-update.json']), release('v2.0.0-dev', BOTH)];
  assert.equal(bridge.pickRelease(mixed, '2.0.0', 'win32'), null);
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
  const base = { platform: 'win32', isPackaged: true, version: '2.0.0', env: {}, settings: {}, now: 100_000_000 };
  assert.equal(bridge.shouldMigrate(base).ok, true);
  assert.equal(bridge.shouldMigrate({ ...base, version: '2.0.0-dev' }).ok, true);
  assert.equal(bridge.shouldMigrate({ ...base, version: '1.9.0' }).ok, false); // not gated -> never before 2.0.0
  assert.equal(bridge.shouldMigrate({ ...base, version: '1.9.0', env: { ATM_FORCE_BRIDGE: '1' } }).ok, false);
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
  // install folder not writable: once a day only
  const blocked = (ago) => ({ ...base, settings: { rustMigrationFailedAt: base.now - ago, rustMigrationBlocked: 'install-dir-not-writable' } });
  assert.equal(bridge.shouldMigrate(blocked(bridge.RETRY_AFTER_MS + 1)).ok, false);
  assert.equal(bridge.shouldMigrate(blocked(bridge.BLOCKED_RETRY_AFTER_MS + 1)).ok, true);
});

test('canWriteDir and isPermissionError', () => {
  const dir = tmpDir();
  assert.equal(bridge.canWriteDir(dir).ok, true);
  assert.deepEqual(fs.readdirSync(dir), []);
  const eperm = Object.assign(new Error('EPERM'), { code: 'EPERM' });
  const roFs = { ...fs, writeFileSync: () => { throw eperm; } };
  const res = bridge.canWriteDir(dir, { fsImpl: roFs });
  assert.equal(res.ok, false);
  assert.equal(bridge.isPermissionError(res.error), true);
  assert.equal(bridge.isPermissionError(new Error('x')), false);
  assert.equal(bridge.canWriteDir(path.join(dir, 'missing')).ok, false);
});

test('acquireLock: one bridge at a time, stale lock taken over', () => {
  const dir = path.join(tmpDir(), 'rust-migration');
  const release1 = bridge.acquireLock(dir);
  assert.equal(typeof release1, 'function');
  assert.equal(bridge.acquireLock(dir), null);
  release1();
  const release2 = bridge.acquireLock(dir);
  assert.equal(typeof release2, 'function');
  assert.equal(typeof bridge.acquireLock(dir, { now: Date.now() + 60 * 60_000 }), 'function'); // crashed holder
});

test('swapWindows: replaces the exe through .new and keeps the old one as .old', () => {
  const dir = tmpDir();
  const exe = path.join(dir, 'ATM Launcher.exe');
  const rust = path.join(dir, 'rust.exe');
  fs.writeFileSync(exe, 'electron');
  fs.writeFileSync(rust, 'rust');
  fs.writeFileSync(`${exe}.old`, 'leftover of an earlier attempt');
  fs.writeFileSync(`${exe}.new`, 'half copy of an earlier attempt');
  const swap = bridge.swapWindows({ execPath: exe, newBinary: rust, expectedSha256: sha256('rust') });
  assert.equal(swap.target, exe);
  assert.equal(fs.readFileSync(exe, 'utf8'), 'rust');
  assert.equal(fs.readFileSync(`${exe}.old`, 'utf8'), 'electron');
  assert.equal(fs.existsSync(`${exe}.new`), false);
  assert.equal(fs.readFileSync(rust, 'utf8'), 'rust'); // the download stays (the Rust side cleans it)
  swap.rollback();
  assert.equal(fs.readFileSync(exe, 'utf8'), 'electron');
  assert.deepEqual(fs.readdirSync(dir).sort(), ['ATM Launcher.exe', 'rust.exe']);
});

test('swapWindows: copy failure or bad copy changes nothing', () => {
  const dir = tmpDir();
  const exe = path.join(dir, 'ATM Launcher.exe');
  fs.writeFileSync(exe, 'electron');
  const failingFs = { ...fs, copyFileSync: () => { throw new Error('disk full'); } };
  assert.throws(() => bridge.swapWindows({ execPath: exe, newBinary: path.join(dir, 'missing'), fsImpl: failingFs }), /disk full/);
  assert.deepEqual(fs.readdirSync(dir), ['ATM Launcher.exe']);
  // missing download: real copyFileSync fails the same way
  assert.throws(() => bridge.swapWindows({ execPath: exe, newBinary: path.join(dir, 'missing') }));
  assert.deepEqual(fs.readdirSync(dir), ['ATM Launcher.exe']);
  // copy whose SHA-256 is wrong
  const rust = path.join(dir, 'rust.exe');
  fs.writeFileSync(rust, 'rust');
  assert.throws(() => bridge.swapWindows({ execPath: exe, newBinary: rust, expectedSha256: sha256('other') }), /corrompue/);
  assert.deepEqual(fs.readdirSync(dir).sort(), ['ATM Launcher.exe', 'rust.exe']);
  assert.equal(fs.readFileSync(exe, 'utf8'), 'electron');
});

test('swapWindows: .new -> exe rename refused (antivirus) is retried, then undone', () => {
  const dir = tmpDir();
  const exe = path.join(dir, 'ATM Launcher.exe');
  const rust = path.join(dir, 'rust.exe');
  fs.writeFileSync(exe, 'electron');
  fs.writeFileSync(rust, 'rust');
  let refusals = 2;
  const busy = Object.assign(new Error('EBUSY'), { code: 'EBUSY' });
  const flakyFs = { ...fs, renameSync: (a, b) => { if (a.endsWith('.new') && refusals-- > 0) throw busy; return fs.renameSync(a, b); } };
  bridge.swapWindows({ execPath: exe, newBinary: rust, fsImpl: flakyFs, retry: { delayMs: 1 } });
  assert.equal(fs.readFileSync(exe, 'utf8'), 'rust');
  // always refused: the Electron exe is renamed back, nothing else left
  fs.writeFileSync(exe, 'electron');
  fs.rmSync(`${exe}.old`);
  const deadFs = { ...fs, renameSync: (a, b) => { if (a.endsWith('.new')) throw busy; return fs.renameSync(a, b); } };
  assert.throws(() => bridge.swapWindows({ execPath: exe, newBinary: rust, fsImpl: deadFs, retry: { delayMs: 1 } }), /EBUSY/);
  assert.equal(fs.readFileSync(exe, 'utf8'), 'electron');
  assert.deepEqual(fs.readdirSync(dir).sort(), ['ATM Launcher.exe', 'rust.exe']);
});

test('swapWindows: rename failure changes nothing', () => {
  const dir = tmpDir();
  const exe = path.join(dir, 'ATM Launcher.exe');
  const rust = path.join(dir, 'rust.exe');
  fs.writeFileSync(rust, 'rust');
  assert.throws(() => bridge.swapWindows({ execPath: exe, newBinary: rust })); // exe doesn't exist
  assert.deepEqual(fs.readdirSync(dir), ['rust.exe']);
  // not writable (Program Files): EPERM, nothing changed
  fs.writeFileSync(exe, 'electron');
  const eperm = Object.assign(new Error('EPERM'), { code: 'EPERM' });
  const roFs = { ...fs, copyFileSync: () => { throw eperm; }, renameSync: () => { throw eperm; } };
  assert.throws(() => bridge.swapWindows({ execPath: exe, newBinary: rust, fsImpl: roFs }), (err) => bridge.isPermissionError(err));
  assert.deepEqual(fs.readdirSync(dir).sort(), ['ATM Launcher.exe', 'rust.exe']);
});

test('swapLinux: atomic replace of the AppImage, executable', () => {
  const dir = tmpDir();
  const appImage = path.join(dir, 'ATM-Launcher.AppImage');
  const rust = path.join(dir, 'rust-migration', 'atm-launcher-linux');
  fs.mkdirSync(path.dirname(rust));
  fs.writeFileSync(appImage, 'electron appimage', { mode: 0o755 });
  fs.writeFileSync(rust, 'rust elf', { mode: 0o644 });
  fs.writeFileSync(path.join(dir, '.ATM-Launcher.AppImage.migrating-7'), 'crashed earlier attempt');
  const swap = bridge.swapLinux({ appImage, newBinary: rust, pid: 42 });
  assert.equal(swap.target, appImage);
  assert.equal(fs.readFileSync(appImage, 'utf8'), 'rust elf');
  assert.equal(fs.readFileSync(`${appImage}.old`, 'utf8'), 'electron appimage');
  if (process.platform !== 'win32') assert.equal(fs.statSync(appImage).mode & 0o777, 0o755); // no mode bits on Windows
  assert.deepEqual(fs.readdirSync(dir).sort(), ['ATM-Launcher.AppImage', 'ATM-Launcher.AppImage.old', 'rust-migration']);
  swap.rollback();
  assert.equal(fs.readFileSync(appImage, 'utf8'), 'electron appimage');
  assert.deepEqual(fs.readdirSync(dir).sort(), ['ATM-Launcher.AppImage', 'rust-migration']);
});

test('swapLinux: no hard links (FAT, ...) -> .old is a copy', () => {
  const dir = tmpDir();
  const appImage = path.join(dir, 'ATM-Launcher.AppImage');
  const rust = path.join(dir, 'rust');
  fs.writeFileSync(appImage, 'electron appimage');
  fs.writeFileSync(rust, 'rust');
  const noLinkFs = { ...fs, linkSync: () => { throw Object.assign(new Error('EPERM'), { code: 'EPERM' }); } };
  const swap = bridge.swapLinux({ appImage, newBinary: rust, fsImpl: noLinkFs });
  assert.equal(fs.readFileSync(appImage, 'utf8'), 'rust');
  swap.rollback();
  assert.equal(fs.readFileSync(appImage, 'utf8'), 'electron appimage');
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

test('probeBinary: exit 0 with the running version, anything else rejects', async () => {
  const dir = tmpDir();
  const prints = (text, code = 0) => fakeBinary(dir, `process.stdout.write(${JSON.stringify(text)});process.exit(${code})`);
  assert.equal(await bridge.probeBinary('/b', '2.0.0', { spawnImpl: prints('ATM Launcher 2.0.0\n') }), 'ATM Launcher 2.0.0');
  assert.equal(await bridge.probeBinary('/b', '2.0.0-dev', { spawnImpl: prints('2.0.0-dev') }), '2.0.0-dev');
  await assert.rejects(bridge.probeBinary('/b', '2.0.0', { spawnImpl: prints('ATM Launcher 2.0.0-dev') }), /pas la version/); // beta binary
  await assert.rejects(bridge.probeBinary('/b', '2.0.0', { spawnImpl: prints('ATM Launcher 12.0.0') }), /pas la version/);
  await assert.rejects(bridge.probeBinary('/b', '2.0.0', { spawnImpl: prints('GLIBC_2.34 not found', 1) }), /ne démarre pas.*code 1.*GLIBC/);
  await assert.rejects(bridge.probeBinary('/b', '2.0.0', { spawnImpl: fakeBinary(dir, 'setTimeout(()=>{},60000)'), timeoutMs: 300 }), /ne répond pas/);
  await assert.rejects(bridge.probeBinary(path.join(dir, 'does-not-exist'), '2.0.0'), /ENOENT/);
});

test('waitForStart: still running or exit 0 resolves, early error exit rejects', async () => {
  const running = nodeChild('setTimeout(()=>{},5000)');
  await bridge.waitForStart(running, { watchMs: 200 });
  running.kill();
  await bridge.waitForStart(nodeChild(''), { watchMs: 3000 });
  await assert.rejects(bridge.waitForStart(nodeChild('process.exit(3)'), { watchMs: 3000 }), /code 3/);
  await assert.rejects(bridge.waitForStart(spawn(path.join(os.tmpdir(), 'atm-no-such-binary'), []), { watchMs: 3000 }), /ENOENT/);
});

// ---------------------------------------------------------------------------
// migrateCore with a fake GitHub, a fake download and a fake Rust binary
// ---------------------------------------------------------------------------

function fakeWorld({ platform = 'win32', binaryData = 'RUST BINARY', checksumFor = null, version = '2.0.0', importExit = 0, startFails = false, startExit = 0, probe = null } = {}) {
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
      if (args[0] === '--version') {
        calls.probed = (calls.probed || 0) + 1;
        return nodeChild(probe ?? `process.stdout.write('ATM Launcher ${version}\\n')`, { stdio: ['ignore', 'pipe', 'pipe'] });
      }
      calls.spawned.push({ bin, args, opts, content: fs.readFileSync(bin, 'utf8') });
      if (startFails) return spawn(path.join(dir, 'nope'), [], opts); // emits 'error' (ENOENT)
      return nodeChild(startExit ? `process.exit(${startExit})` : '');
    },
    retry: { delayMs: 1 },
    homeDir: dir,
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
  assert.equal(w.calls.spawned[0].opts.cwd, path.dirname(w.execPath));
  assert.equal(w.calls.spawned[0].content, 'RUST BINARY');
  assert.equal(w.calls.probed, 1);
  assert.equal(fs.existsSync(`${w.execPath}.new`), false);
  assert.equal(w.calls.github[0], 'https://api.test/repos/owner/repo/releases/tags/v2.0.0');
  assert.deepEqual([...new Set(w.calls.sent.map((s) => s.phase))], ['preparing', 'downloading', 'installing', 'restarting']);
});

test('migrateCore (Linux, beta): replaces the AppImage from the v2.0.0-dev release', async () => {
  const w = fakeWorld({ platform: 'linux', version: '2.0.0-dev' });
  await bridge.migrateCore(w.ctx);
  assert.equal(fs.readFileSync(w.appImage, 'utf8'), 'RUST BINARY');
  assert.equal(fs.readFileSync(`${w.appImage}.old`, 'utf8'), 'ELECTRON');
  if (process.platform !== 'win32') assert.equal(fs.statSync(w.appImage).mode & 0o777, 0o755); // no mode bits on Windows
  assert.equal(w.calls.spawned[0].bin, w.appImage);
  assert.equal(w.calls.spawned[0].opts.cwd, w.dir);
  assert.equal(w.calls.github[0], 'https://api.test/repos/owner/repo/releases/tags/v2.0.0-dev');
});

test('migrateCore: an official player never gets the beta binary', async () => {
  const w = fakeWorld({ platform: 'linux', version: '2.0.0-dev' });
  w.ctx.version = '2.0.0'; // running "2.0.0" but only v2.0.0-dev exists in the fake GitHub
  await assert.rejects(bridge.migrateCore(w.ctx), /introuvable/);
  assert.deepEqual(w.calls.github, ['https://api.test/repos/owner/repo/releases/tags/v2.0.0']);
  assert.equal(w.calls.download, 0);
});

test('migrateCore: a binary that cannot run here is never swapped in', async () => {
  for (const platform of ['win32', 'linux']) {
    const w = fakeWorld({ platform, probe: `process.stderr.write('version GLIBC_2.34 not found');process.exit(1)` });
    await assert.rejects(bridge.migrateCore(w.ctx), (err) => /ne démarre pas/.test(err.message) && bridge.isLastingFailure(err));
    const installed = platform === 'win32' ? w.execPath : w.appImage;
    assert.equal(fs.readFileSync(installed, 'utf8'), 'ELECTRON');
    assert.deepEqual(fs.readdirSync(path.dirname(installed)), [path.basename(installed)]);
    assert.equal(fs.existsSync(w.importOut), false); // no account handed to a binary that can't run
    assert.equal(w.calls.spawned.length, 0);
  }
});

test('migrateCore: Rust launcher that exits with an error right after --migrated is rolled back (both OSes)', async () => {
  for (const platform of ['win32', 'linux']) {
    const w = fakeWorld({ platform, startExit: 1 });
    await assert.rejects(bridge.migrateCore(w.ctx), /arrêté au démarrage/);
    const installed = platform === 'win32' ? w.execPath : w.appImage;
    assert.equal(fs.readFileSync(installed, 'utf8'), 'ELECTRON');
    assert.deepEqual(fs.readdirSync(path.dirname(installed)), [path.basename(installed)]);
    assert.ok(w.calls.log.includes('rolled back'));
  }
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
