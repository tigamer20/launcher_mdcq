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
const telemetry = require('../src/main/telemetry');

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
  fs.writeFileSync(path.join(dir, 'bridge.lock'), '999999'); // a fresh lock from a launcher that quit
  assert.equal(bridge.acquireLock(dir, { isAlive: () => true }), null); // holder still running: wait
  const release3 = bridge.acquireLock(dir, { isAlive: () => false }); // holder gone: taken over at once
  assert.equal(typeof release3, 'function');
  release3();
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

function fakeWorld({ platform = 'win32', binaryData = 'RUST BINARY', checksumFor = null, version = '2.0.0', importExit = 0, startFails = false, startExit = 0, probe = null, probeVersion = null } = {}) {
  const dir = tmpDir();
  const name = bridge.assetName(platform);
  const sums = sha256(checksumFor ?? binaryData);
  const releases = {
    [`v${version}`]: release(`v${version}`, [name, `${name}.sha256`, 'app-update.json']),
  };
  const texts = { [`https://example.test/dl/${name}.sha256`]: `${sums}  ${name}\n` };
  const calls = { github: [], download: 0, spawned: [], log: [], sent: [], telemetry: [] };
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
        return nodeChild(probe ?? `process.stdout.write('ATM Launcher ${probeVersion || version}\\n')`, { stdio: ['ignore', 'pipe', 'pipe'] });
      }
      calls.spawned.push({ bin, args, opts, content: fs.readFileSync(bin, 'utf8') });
      if (startFails) return spawn(path.join(dir, 'nope'), [], opts); // emits 'error' (ENOENT)
      return nodeChild(startExit ? `process.exit(${startExit})` : '');
    },
    retry: { delayMs: 1 },
    homeDir: dir,
    send: (s) => calls.sent.push(s),
    log: (m) => calls.log.push(m),
    telemetry: (event, data) => calls.telemetry.push({ event, data }),
  };
  return { dir, ctx, calls, execPath, appImage, importOut, name, releases, sums };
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
// 1.5.1: target release choice (one-open migration), official players and the beta
// ---------------------------------------------------------------------------

const rel = (tag, names = BOTH, extra = {}) => release(tag, names, extra);

test('pickMigrationTarget: newest official >= 2.0.0 with the asset; pre-releases only for the beta', () => {
  const list = [rel('v2.1.0-dev'), rel('v2.0.1'), rel('v2.0.0'), rel('v2.0.0-dev'), rel('v1.5.1'), rel('v1.5.0')];
  assert.equal(bridge.pickMigrationTarget(list, { platform: 'win32' }).version, '2.0.1');
  assert.equal(bridge.pickMigrationTarget(list, { platform: 'linux', beta: true }).version, '2.1.0-dev');
  assert.equal(bridge.pickMigrationTarget(list, { platform: 'darwin', beta: true }), null);
  // the official 2.0.0 is newer than its own beta
  assert.equal(bridge.pickMigrationTarget([rel('v2.0.0-dev'), rel('v2.0.0')], { platform: 'win32', beta: true }).version, '2.0.0');
  // the beta the player declined is skipped
  assert.equal(bridge.pickMigrationTarget([rel('v2.1.0-dev'), rel('v2.0.0')], { platform: 'win32', beta: true, declinedBeta: '2.1.0-dev' }).version, '2.0.0');
  // a release with prerelease: true (even without -dev) is a beta; drafts, other tags and missing assets are skipped
  assert.equal(bridge.pickMigrationTarget([rel('v2.0.0', BOTH, { prerelease: true })], { platform: 'win32' }), null);
  assert.equal(bridge.pickMigrationTarget([rel('v2.0.0', BOTH, { draft: true })], { platform: 'win32' }), null);
  assert.equal(bridge.pickMigrationTarget([rel('v2.0.0-rc1'), rel('2.0.0')], { platform: 'win32', beta: true }), null);
  assert.equal(bridge.pickMigrationTarget([rel('v2.0.1', ['app-update.json']), rel('v2.0.0')], { platform: 'linux' }).version, '2.0.0');
  assert.equal(bridge.pickMigrationTarget([rel('v2.0.0', ['atm-launcher-linux'])], { platform: 'linux' }), null);
  assert.equal(bridge.pickMigrationTarget(null, { platform: 'linux' }), null);
  assert.equal(bridge.pickMigrationTarget([null, {}, { tag_name: 5 }], { platform: 'linux' }), null);
  const picked = bridge.pickMigrationTarget([rel('v2.0.0')], { platform: 'win32' });
  assert.equal(picked.binary.name, 'atm-launcher-windows.exe');
  assert.equal(picked.checksum.name, 'atm-launcher-windows.exe.sha256');
});

// What the startup update does (updater.checkForUpdates) without Electron: newest official / newer accepted beta.
function startupTarget(releases, current, { beta = false, acceptBeta = true } = {}) {
  const list = releases.filter((r) => !r.draft && /^v\d+\.\d+\.\d+(-dev)?$/.test(r.tag_name));
  const official = list.find((r) => !r.prerelease) || null;
  const dev = list.find((r) => r.prerelease) || null;
  const v = (r) => r.tag_name.slice(1);
  const { isNewer } = require('../src/main/semver');
  const foundOfficial = official && isNewer(v(official), current) ? official : null;
  const foundBeta = beta && dev && isNewer(v(dev), current) && (!official || isNewer(v(dev), v(official))) ? dev : null;
  return (acceptBeta && foundBeta) || foundOfficial;
}

test('handoffTarget: an official player never migrates while no official 2.0 exists', () => {
  const today = [rel('v2.0.0-dev'), rel('v1.5.1', ['app-update.json']), rel('v1.5.0', ['app-update.json'])];
  for (const current of ['1.5.0', '1.5.1']) {
    for (const platform of ['win32', 'linux']) {
      const target = startupTarget(today, current); // official player: beta off
      assert.equal(bridge.handoffTarget({ version: current, target, releases: today, platform }), null, `${current} ${platform}`);
      // even handed the beta release by mistake, the choice for an official target stays official
      assert.equal(bridge.handoffTarget({ version: current, target: rel('v2.0.0'), releases: today, platform }), null);
    }
  }
  // beta player who declined the 2.0.0-dev prompt: stays too
  assert.equal(bridge.handoffTarget({ version: '1.5.1', target: startupTarget(today, '1.5.1', { beta: true, acceptBeta: false }), releases: today, platform: 'win32' }), null);
  assert.equal(bridge.handoffTarget({ version: '1.5.1', target: null, releases: today, platform: 'win32' }), null);
});

test('handoffTarget: official 2.0 -> migrate in one open; beta players get the newest beta they accepted', () => {
  const later = [rel('v2.1.0-dev'), rel('v2.0.0'), rel('v2.0.0-dev'), rel('v1.5.1', ['app-update.json'])];
  const official = bridge.handoffTarget({ version: '1.5.1', target: startupTarget(later, '1.5.1'), releases: later, platform: 'win32' });
  assert.equal(official.tag_name, 'v2.0.0');
  const beta = bridge.handoffTarget({ version: '1.5.1', target: startupTarget(later, '1.5.1', { beta: true }), releases: later, platform: 'linux' });
  assert.equal(beta.tag_name, 'v2.1.0-dev');
  // beta on, but no newer beta than the official: the official
  const onlyOfficial = [rel('v2.0.0'), rel('v2.0.0-dev')];
  assert.equal(bridge.handoffTarget({ version: '1.5.1', target: startupTarget(onlyOfficial, '1.5.1', { beta: true }), releases: onlyOfficial, platform: 'win32' }).tag_name, 'v2.0.0');
  // beta player of 1.5.x with only 2.0.0-dev out (today): migrates to it once accepted
  const today = [rel('v2.0.0-dev'), rel('v1.5.1', ['app-update.json'])];
  assert.equal(bridge.handoffTarget({ version: '1.5.1', target: startupTarget(today, '1.5.1', { beta: true }), releases: today, platform: 'win32' }).tag_name, 'v2.0.0-dev');
  // official 2.0 without any Rust binary for this OS: normal update instead
  const noAsset = [rel('v2.0.0', ['app-update.json']), rel('v1.5.1')];
  assert.equal(bridge.handoffTarget({ version: '1.5.1', target: startupTarget(noAsset, '1.5.1'), releases: noAsset, platform: 'win32' }), null);
  assert.equal(bridge.handoffTarget({ version: '1.5.1', target: startupTarget(later, '1.5.1'), releases: later, platform: 'darwin' }), null);
  // a 2.x Electron keeps its own flow (same release, after the update)
  assert.equal(bridge.handoffTarget({ version: '2.0.0', target: rel('v2.0.1'), releases: [rel('v2.0.1')], platform: 'win32' }), null);
  // a 1.x update target: normal update
  assert.equal(bridge.handoffTarget({ version: '1.5.0', target: rel('v1.5.1'), releases: [rel('v1.5.1'), rel('v2.0.0-dev')], platform: 'win32' }), null);
});

test('shouldMigrate: < 2.0.0 only with a Rust-era target; stayOnElectron always wins', () => {
  const base = { platform: 'win32', isPackaged: true, version: '1.5.1', env: {}, settings: {}, now: 100_000_000 };
  assert.equal(bridge.shouldMigrate(base).ok, false);
  assert.equal(bridge.shouldMigrate({ ...base, target: '2.0.0' }).ok, true);
  assert.equal(bridge.shouldMigrate({ ...base, target: '2.0.0-dev' }).ok, true);
  assert.equal(bridge.shouldMigrate({ ...base, target: '1.6.0' }).ok, false);
  assert.equal(bridge.shouldMigrate({ ...base, target: '2.0.0', settings: { stayOnElectron: true } }).ok, false);
  assert.equal(bridge.shouldMigrate({ ...base, version: '2.0.0', settings: { stayOnElectron: true } }).ok, false);
  // every other safeguard still applies
  assert.equal(bridge.shouldMigrate({ ...base, target: '2.0.0', isPackaged: false }).ok, false);
  assert.equal(bridge.shouldMigrate({ ...base, target: '2.0.0', isOldApp: true }).ok, false);
  assert.equal(bridge.shouldMigrate({ ...base, target: '2.0.0', platform: 'linux' }).ok, false);
  assert.equal(bridge.shouldMigrate({ ...base, target: '2.0.0', settings: { rustMigrationFailedAt: base.now - 60_000 } }).ok, false);
});

test('migrateCore (one open, 1.5.1 -> v2.0.0): uses the given release, probes the target version, reports success', async () => {
  const w = fakeWorld({ version: '2.0.0' });
  w.ctx.version = '1.5.1';
  w.ctx.release = w.releases['v2.0.0'];
  await bridge.migrateCore(w.ctx);
  assert.equal(fs.readFileSync(w.execPath, 'utf8'), 'RUST BINARY');
  assert.ok(!w.calls.github.some((u) => /releases\/tags/.test(u))); // no lookup of the running version's release
  assert.deepEqual(w.calls.telemetry, [{ event: 'migration', data: { target: '2.0.0', outcome: 'success' } }]);
  assert.equal(w.calls.sent[0].version, '2.0.0');
  const binary = path.join(w.ctx.userData, 'rust-migration', w.name);
  assert.equal(bridge.parseSha256(fs.readFileSync(`${binary}.sha256`, 'utf8'), w.name), w.sums); // cache hint kept
});

test('migrateCore (one open): refuses a release that is not Rust-era', async () => {
  const w = fakeWorld({ version: '1.6.0' });
  w.ctx.version = '1.5.1';
  w.ctx.release = w.releases['v1.6.0'];
  await assert.rejects(bridge.migrateCore(w.ctx), /nouveau launcher/);
  assert.equal(w.calls.download, 0);
  assert.equal(w.calls.telemetry[0].data.outcome, 'failed');
  assert.equal(w.calls.telemetry[0].data.step, 'release');
});

test('migrateCore: reuses the cached binary when its SHA-256 matches, downloads again when it does not', async () => {
  const w = fakeWorld();
  const dir = path.join(w.ctx.userData, 'rust-migration');
  const binary = path.join(dir, w.name);
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(binary, 'RUST BINARY');
  fs.writeFileSync(`${binary}.sha256`, `${w.sums}  ${w.name}\n`);
  await bridge.migrateCore(w.ctx);
  assert.equal(w.calls.download, 0);
  assert.ok(w.calls.log.some((m) => /reusing/.test(m)));
  assert.equal(fs.readFileSync(w.execPath, 'utf8'), 'RUST BINARY');

  // cached file changed on disk (sidecar still says the right hash): downloaded again
  const w2 = fakeWorld();
  const binary2 = path.join(w2.ctx.userData, 'rust-migration', w2.name);
  fs.mkdirSync(path.dirname(binary2), { recursive: true });
  fs.writeFileSync(binary2, 'OLD BUILD');
  fs.writeFileSync(`${binary2}.sha256`, `${w2.sums}  ${w2.name}\n`);
  await bridge.migrateCore(w2.ctx);
  assert.equal(w2.calls.download, 1);
  assert.equal(fs.readFileSync(w2.execPath, 'utf8'), 'RUST BINARY');

  // no sidecar (or another build's): downloaded again
  const w3 = fakeWorld();
  const binary3 = path.join(w3.ctx.userData, 'rust-migration', w3.name);
  fs.mkdirSync(path.dirname(binary3), { recursive: true });
  fs.writeFileSync(binary3, 'RUST BINARY');
  fs.writeFileSync(`${binary3}.sha256`, `${'0'.repeat(64)}  ${w3.name}\n`);
  await bridge.migrateCore(w3.ctx);
  assert.equal(w3.calls.download, 1);
});

test('migrateCore: telemetry report for failed (with step) and rolled_back', async () => {
  const probeFail = fakeWorld({ probe: `process.stderr.write('GLIBC_2.34 not found');process.exit(1)` });
  await assert.rejects(bridge.migrateCore(probeFail.ctx));
  assert.equal(probeFail.calls.telemetry.length, 1);
  const p = probeFail.calls.telemetry[0];
  assert.equal(p.event, 'migration');
  assert.equal(p.data.outcome, 'failed');
  assert.equal(p.data.step, 'probe');
  assert.match(p.data.reason, /ne démarre pas/);
  assert.ok(p.data.reason.length <= 120);

  const corrupt = fakeWorld({ checksumFor: 'other' });
  await assert.rejects(bridge.migrateCore(corrupt.ctx));
  assert.deepEqual([corrupt.calls.telemetry[0].data.outcome, corrupt.calls.telemetry[0].data.step], ['failed', 'download']);

  const rolled = fakeWorld({ platform: 'linux', startExit: 1 });
  await assert.rejects(bridge.migrateCore(rolled.ctx));
  assert.deepEqual(rolled.calls.telemetry[0].data, { target: '2.0.0', outcome: 'rolled_back', step: 'start', reason: "Le nouveau launcher s'est arrêté au démarrage (code 1)." });

  const notFound = fakeWorld();
  notFound.ctx.version = '3.0.0';
  await assert.rejects(bridge.migrateCore(notFound.ctx));
  assert.deepEqual([notFound.calls.telemetry[0].data.target, notFound.calls.telemetry[0].data.step], ['3.0.0', 'release']);

  // a telemetry hook that throws never changes the outcome
  const w = fakeWorld();
  w.ctx.telemetry = () => { throw new Error('boom'); };
  await bridge.migrateCore(w.ctx);
});

// ---------------------------------------------------------------------------
// 1.5.1: silent compatibility test (never swaps)
// ---------------------------------------------------------------------------

test('shouldProbe and probeDue', () => {
  const base = { platform: 'win32', isPackaged: true, version: '1.5.1', env: {}, settings: {}, now: 1_000_000_000 };
  assert.equal(bridge.shouldProbe(base).ok, true);
  assert.equal(bridge.shouldProbe({ ...base, version: '2.0.0' }).ok, false);
  assert.equal(bridge.shouldProbe({ ...base, isPackaged: false }).ok, false);
  assert.equal(bridge.shouldProbe({ ...base, isPackaged: false, env: { ATM_FORCE_BRIDGE: '1' } }).ok, true);
  assert.equal(bridge.shouldProbe({ ...base, platform: 'darwin' }).ok, false);
  assert.equal(bridge.shouldProbe({ ...base, isOldApp: true }).ok, false);
  assert.equal(bridge.shouldProbe({ ...base, settings: { stayOnElectron: true } }).ok, false);
  assert.equal(bridge.shouldProbe({ ...base, settings: { rustProbe: { checkedAt: base.now - 60_000 } } }).ok, false);
  assert.equal(bridge.shouldProbe({ ...base, settings: { rustProbe: { checkedAt: base.now - bridge.PROBE_CHECK_EVERY_MS } } }).ok, true);
  assert.equal(bridge.shouldProbe({ ...base, settings: { rustProbe: { checkedAt: base.now + 60_000 } } }).ok, true); // clock went back
  const now = base.now;
  assert.equal(bridge.probeDue(null, '2.0.0-dev', now), true);
  assert.equal(bridge.probeDue({ target: '2.0.0-dev', at: now - 60_000 }, '2.0.0-dev', now), false);
  assert.equal(bridge.probeDue({ target: '2.0.0-dev', at: now - 60_000 }, '2.0.0', now), true); // new build: tested at once
  assert.equal(bridge.probeDue({ target: '2.0.0-dev', at: now - bridge.PROBE_EVERY_MS }, '2.0.0-dev', now), true);
});

function probeWorld({ platform = 'win32', binaryData = 'RUST BINARY', checksumFor = null, releases = null, probe = null, listFails = false } = {}) {
  const dir = tmpDir();
  const name = bridge.assetName(platform);
  const list = releases || [rel('v2.0.0-dev'), rel('v1.5.1', ['app-update.json'])];
  const sum = sha256(checksumFor ?? binaryData);
  const installDir = path.join(dir, 'install');
  fs.mkdirSync(installDir);
  fs.writeFileSync(path.join(installDir, 'ATM Launcher.exe'), 'ELECTRON');
  const calls = { github: [], fetched: [], spawned: [], telemetry: [], log: [] };
  const ctx = {
    platform,
    repo: 'owner/repo',
    userData: path.join(dir, 'userData'),
    githubApi: 'https://api.test',
    github: async (url) => {
      calls.github.push(url);
      if (url === 'https://api.test/repos/owner/repo/releases?per_page=30') {
        if (listFails) throw new Error('GitHub HTTP 403');
        return { json: async () => list };
      }
      if (url.endsWith('.sha256')) return { text: async () => `${sum}  ${name}\n` };
      throw new Error(`unexpected ${url}`);
    },
    fetchImpl: async (url) => {
      calls.fetched.push(url);
      return new Response(Buffer.from(binaryData));
    },
    sha256File: async (file) => sha256(fs.readFileSync(file)),
    spawnImpl: (_bin, args) => {
      calls.spawned.push(args);
      return nodeChild(probe ?? `process.stdout.write('2.0.0-dev\\n')`, { stdio: ['ignore', 'pipe', 'pipe'] });
    },
    now: 5_000_000_000,
    telemetry: (event, data) => calls.telemetry.push({ event, data }),
    log: (m) => calls.log.push(m),
  };
  return { dir, ctx, calls, installDir, name, binary: path.join(ctx.userData, 'rust-migration', name) };
}

test('probeCore: downloads the newest Rust build (beta included), runs --version only, never swaps', async () => {
  const w = probeWorld();
  const state = await bridge.probeCore(w.ctx);
  assert.deepEqual(state, { checkedAt: w.ctx.now, target: '2.0.0-dev', at: w.ctx.now, ok: true, reason: null });
  assert.deepEqual(w.calls.spawned, [['--version']]);
  assert.deepEqual(w.calls.telemetry, [{ event: 'probe', data: { target: '2.0.0-dev', ok: true } }]);
  assert.equal(fs.readFileSync(w.binary, 'utf8'), 'RUST BINARY');
  assert.equal(bridge.parseSha256(fs.readFileSync(`${w.binary}.sha256`, 'utf8'), w.name), sha256('RUST BINARY'));
  assert.deepEqual(fs.readdirSync(w.installDir), ['ATM Launcher.exe']); // nothing replaced
  assert.equal(fs.readFileSync(path.join(w.installDir, 'ATM Launcher.exe'), 'utf8'), 'ELECTRON');
  assert.equal(w.calls.fetched.length, 1);

  // same build a few hours later: not tested again (no download, no --version, no report)
  const again = await bridge.probeCore({ ...w.ctx, state, now: w.ctx.now + 60 * 60_000 });
  assert.equal(again.target, '2.0.0-dev');
  assert.equal(again.at, w.ctx.now);
  assert.deepEqual(w.calls.spawned, [['--version']]);
  assert.equal(w.calls.telemetry.length, 1);

  // a day later: tested again from the cache (no new download)
  await bridge.probeCore({ ...w.ctx, state, now: w.ctx.now + bridge.PROBE_EVERY_MS });
  assert.equal(w.calls.fetched.length, 1);
  assert.equal(w.calls.spawned.length, 2);
  assert.ok(w.calls.log.some((m) => /reusing/.test(m)));
});

test('probeCore: an official 2.0 is preferred to its beta; a build that cannot run is reported, not swapped', async () => {
  const w = probeWorld({
    platform: 'linux',
    releases: [rel('v2.0.0-dev'), rel('v2.0.0')],
    probe: `process.stderr.write('version GLIBC_2.34 not found');process.exit(1)`,
  });
  const state = await bridge.probeCore(w.ctx);
  assert.equal(state.target, '2.0.0');
  assert.equal(state.ok, false);
  assert.match(state.reason, /GLIBC/);
  assert.equal(w.calls.telemetry[0].data.ok, false);
  assert.equal(w.calls.telemetry[0].data.target, '2.0.0');
  assert.match(w.calls.telemetry[0].data.reason, /ne démarre pas/);
  assert.deepEqual(w.calls.spawned, [['--version']]);
  if (process.platform !== 'win32') assert.equal(fs.statSync(w.binary).mode & 0o777, 0o755);
});

test('probeCore: network/GitHub/download problems are dropped silently (no report), nothing left half-written', async () => {
  const noList = probeWorld({ listFails: true });
  const s1 = await bridge.probeCore(noList.ctx);
  assert.deepEqual(s1, { checkedAt: noList.ctx.now });
  assert.equal(noList.calls.telemetry.length, 0);

  const corrupt = probeWorld({ checksumFor: 'other build' });
  const s2 = await bridge.probeCore(corrupt.ctx);
  assert.equal(s2.target, undefined);
  assert.equal(corrupt.calls.telemetry.length, 0);
  assert.equal(corrupt.calls.spawned.length, 0);
  assert.equal(fs.existsSync(corrupt.binary), false);
  assert.equal(fs.existsSync(`${corrupt.binary}.part`), false);

  const none = probeWorld({ releases: [rel('v1.5.1'), rel('v2.0.0-dev', ['app-update.json'])] });
  const s3 = await bridge.probeCore(none.ctx);
  assert.deepEqual(s3, { checkedAt: none.ctx.now });
  assert.equal(none.calls.github.length, 1);

  // an installation started meanwhile: no download, retried at the next start
  const busy = probeWorld();
  busy.ctx.isBusy = () => true;
  const s4 = await bridge.probeCore(busy.ctx);
  assert.equal(s4.checkedAt, undefined);
  assert.equal(busy.calls.fetched.length, 0);
});

test('downloadVerified: SHA-256 checked while streaming, stalls and oversize given up', async () => {
  const dir = tmpDir();
  const dest = path.join(dir, 'sub', 'bin');
  const ok = async () => new Response(Buffer.from('payload'));
  await bridge.downloadVerified({ url: 'x', dest, expected: sha256('payload'), fetchImpl: ok, executable: true });
  assert.equal(fs.readFileSync(dest, 'utf8'), 'payload');
  if (process.platform !== 'win32') assert.equal(fs.statSync(dest).mode & 0o777, 0o755);
  await assert.rejects(bridge.downloadVerified({ url: 'x', dest: path.join(dir, 'bad'), expected: sha256('other'), fetchImpl: ok }), /SHA-256/);
  assert.deepEqual(fs.readdirSync(dir).sort(), ['sub']);
  await assert.rejects(bridge.downloadVerified({ url: 'x', dest: path.join(dir, 'big'), expected: sha256('payload'), maxBytes: 3, fetchImpl: ok }), /plus gros/);
  await assert.rejects(bridge.downloadVerified({ url: 'x', dest: path.join(dir, 'e'), expected: 'a', fetchImpl: async () => new Response('no', { status: 404 }) }), /HTTP 404/);
  // a server that sends one chunk then nothing
  const stalled = async (_url, { signal }) =>
    new Response(new ReadableStream({ start(c) { c.enqueue(new Uint8Array([1, 2])); signal.addEventListener('abort', () => c.error(signal.reason)); } }));
  const started = Date.now();
  await assert.rejects(bridge.downloadVerified({ url: 'x', dest: path.join(dir, 's'), expected: 'a', fetchImpl: stalled, stallMs: 200 }), /bloqué/);
  assert.ok(Date.now() - started < 5000);
  assert.deepEqual(fs.readdirSync(dir).sort(), ['sub']);
});

// ---------------------------------------------------------------------------
// Telemetry (src/main/telemetry.js): payload shape and validation, same rules as the admin website
// ---------------------------------------------------------------------------

const ID = '3b241101-e2bb-4255-8caf-4136c566a962';
const BASE = { installId: ID, launcher: 'electron', version: '1.5.1', platform: 'win32', osVersion: '10.0.22631', arch: 'x64' };

test('telemetry.buildPayload: contract shape for every event', () => {
  const start = telemetry.buildPayload({ ...BASE, player: 'Steve_1' }, 'start', { startupMs: 1234.6 });
  assert.deepEqual(start, {
    installId: ID, player: 'Steve_1', launcher: 'electron', version: '1.5.1', channel: 'official', os: 'windows',
    osVersion: '10.0.22631', arch: 'x64', event: 'start', data: { startupMs: 1235 },
  });
  assert.equal(telemetry.buildPayload({ ...BASE, version: '2.0.0-dev', platform: 'linux' }, 'start', {}).channel, 'beta');
  assert.equal(telemetry.buildPayload({ ...BASE, beta: true }, 'start', {}).channel, 'beta'); // beta turned on, official build
  assert.equal(telemetry.buildPayload({ ...BASE, platform: 'darwin' }, 'start', {}).os, 'macos');
  assert.equal(telemetry.buildPayload({ ...BASE, platform: 'freebsd' }, 'start', {}), null);
  assert.equal('player' in telemetry.buildPayload({ ...BASE, player: 'bad name!' }, 'start', {}), false);
  assert.deepEqual(telemetry.buildPayload(BASE, 'probe', { target: 'v2.0.0-dev', ok: 0, reason: '  x  ' }).data, { target: '2.0.0-dev', ok: false, reason: 'x' });
  assert.equal(telemetry.buildPayload(BASE, 'probe', { ok: true }), null); // target required
  assert.deepEqual(telemetry.buildPayload(BASE, 'migration', { target: '2.0.0', outcome: 'rolled_back', step: 'start', reason: 'r'.repeat(300), extra: 1 }).data,
    { target: '2.0.0', outcome: 'rolled_back', step: 'start', reason: 'r'.repeat(120) });
  assert.equal(telemetry.buildPayload(BASE, 'migration', { target: '2.0.0', outcome: 'maybe' }), null);
  assert.deepEqual(telemetry.buildPayload(BASE, 'launch', { prepMs: 99_999_999, solo: 1 }).data, { prepMs: 3_600_000, solo: true });
  assert.deepEqual(telemetry.buildPayload(BASE, 'launch', { prepMs: -5 }).data, { prepMs: 0 });
  assert.deepEqual(telemetry.buildPayload(BASE, 'error', { code: 'install_ENOSPC', message: 'm'.repeat(500) }).data.message.length, 200);
  assert.equal(telemetry.buildPayload(BASE, 'error', {}), null);
  assert.equal(telemetry.buildPayload(BASE, 'other', {}), null);
  assert.equal(telemetry.buildPayload({ ...BASE, installId: 'nope' }, 'start', {}), null);
  // home folder never leaves the PC
  const home = os.homedir();
  const msg = telemetry.buildPayload(BASE, 'error', { code: 'x', message: `ENOENT ${path.join(home, 'AppData', 'x')}` }).data.message;
  assert.ok(!msg.includes(home) || home.length <= 2);
  for (const p of [start]) assert.ok(Buffer.byteLength(JSON.stringify(p)) <= telemetry.MAX_BODY);
});

test('telemetry.validatePayload: strict (unknown keys, types, limits)', () => {
  const good = telemetry.buildPayload(BASE, 'launch', { prepMs: 10, solo: false });
  assert.deepEqual(telemetry.validatePayload(good), { ok: true });
  const bad = (patch) => telemetry.validatePayload({ ...good, ...patch }).ok;
  assert.equal(bad({ extra: 1 }), false);
  assert.equal(bad({ installId: ID.replace('4255', '1255') }), false); // not a v4 UUID
  assert.equal(bad({ player: 'x'.repeat(17) }), false);
  assert.equal(bad({ launcher: 'tauri' }), false);
  assert.equal(bad({ version: '1.5' }), false);
  assert.equal(bad({ version: '1.5.1-beta' }), false);
  assert.equal(bad({ channel: 'dev' }), false);
  assert.equal(bad({ os: 'win32' }), false);
  assert.equal(bad({ osVersion: 'x'.repeat(65) }), false);
  assert.equal(bad({ arch: 'x'.repeat(17) }), false);
  assert.equal(bad({ event: 'crash' }), false);
  assert.equal(bad({ data: { prepMs: 1.5 } }), false);
  assert.equal(bad({ data: { prepMs: 3_600_001 } }), false);
  assert.equal(bad({ data: { solo: 'yes' } }), false);
  assert.equal(bad({ data: { other: 1 } }), false);
  assert.equal(bad({ data: [] }), false);
  assert.equal(bad({ event: 'error', data: { code: 'x'.repeat(41) } }), false);
  assert.equal(bad({ event: 'error', data: { code: 'ok', message: 'x'.repeat(201) } }), false);
  assert.equal(bad({ event: 'probe', data: { target: '2.0.0', ok: true, reason: 'x'.repeat(121) } }), false);
  assert.equal(bad({ event: 'migration', data: { target: '2.0.0', outcome: 'failed', step: 'x'.repeat(41) } }), false);
  assert.equal(bad({ event: 'start', data: { startupMs: 600_001 } }), false);
  assert.equal(telemetry.validatePayload(null).ok, false);
  assert.equal(telemetry.validatePayload([]).ok, false);
});

test('telemetry: endpoint, install id, error codes', () => {
  assert.equal(telemetry.endpointOf('https://atm.onrender.com/'), 'https://atm.onrender.com/api/launcher/telemetry');
  assert.equal(telemetry.endpointOf('http://127.0.0.1:8099'), 'http://127.0.0.1:8099/api/launcher/telemetry');
  assert.equal(telemetry.endpointOf('https://ton-site-admin.onrender.com/'), null); // committed placeholder
  assert.equal(telemetry.endpointOf(''), null);
  assert.equal(telemetry.endpointOf('file:///etc/passwd'), null);
  assert.equal(telemetry.endpointOf('not a url'), null);
  let saved = null;
  const id = telemetry.ensureInstallId({}, (s) => (saved = s));
  assert.match(id, /^[0-9a-f-]{36}$/);
  assert.deepEqual(saved, { telemetryId: id });
  saved = null;
  assert.equal(telemetry.ensureInstallId({ telemetryId: ID }, (s) => (saved = s)), ID);
  assert.equal(saved, null);
  assert.notEqual(telemetry.ensureInstallId({ telemetryId: 'garbage' }, () => {}), 'garbage');
  assert.equal(telemetry.ensureInstallId({}, () => { throw new Error('read-only'); }).length, 36);
  assert.equal(telemetry.errorCode('install', Object.assign(new Error('x'), { code: 'ENOSPC' })), 'install_ENOSPC');
  assert.equal(telemetry.errorCode('play', new Error('Échec du téléchargement de https://x (HTTP 503)')), 'play_network');
  assert.equal(telemetry.errorCode('play', new Error('Fichier corrompu: mods/a.jar')), 'play_corrupt');
  assert.equal(telemetry.errorCode('play', new Error('Java introuvable')), 'play_java');
  assert.equal(telemetry.errorCode('play', new Error('quelque chose')), 'play_failed');
  assert.equal(telemetry.errorCode('install', { cancelled: true, message: 'Installation annulée.' }), null);
  assert.equal(telemetry.errorCode('play', Object.assign(new Error('maintenance'), { expected: true })), null);
  assert.ok(telemetry.errorCode('x'.repeat(50), new Error('y')).length <= 40);
  assert.deepEqual(telemetry.sanitizeData('error', { code: 'a b/é:c', message: 'm' }), { code: 'ab:c', message: 'm' }); // site charset
  assert.equal(telemetry.validatePayload({ installId: '3f2b8c1e-9a4d-4f6b-8e2a-1c5d7e9f0a1b', launcher: 'electron', version: '1.5.1', channel: 'official', os: 'windows', osVersion: '10', arch: 'x64', event: 'error', data: { code: 'a b' } }).ok, false);
});

test('telemetry.track: one POST with a valid body; nothing when not configured; never throws', async () => {
  telemetry.reset();
  const posts = [];
  const fetchImpl = async (url, opts) => {
    posts.push({ url, opts, body: JSON.parse(opts.body) });
    return new Response(null, { status: 204 });
  };
  await telemetry.track('start', { startupMs: 5 }); // not configured
  telemetry.configure({ serverUrl: 'https://ton-site-admin.onrender.com/', version: '1.5.1', loadSettings: () => ({}), saveSettings: () => {}, fetchImpl });
  await telemetry.track('start', { startupMs: 5 }); // placeholder address: unknown
  assert.equal(posts.length, 0);
  let settings = {};
  telemetry.configure({ serverUrl: 'https://admin.test/', version: '1.5.1', loadSettings: () => settings, saveSettings: (p) => (settings = { ...settings, ...p }), getPlayer: () => 'Steve', fetchImpl });
  await telemetry.track('launch', { prepMs: 42, solo: true });
  await telemetry.track('nope', {}); // invalid: dropped
  assert.equal(posts.length, 1);
  assert.equal(posts[0].url, 'https://admin.test/api/launcher/telemetry');
  assert.equal(posts[0].opts.method, 'POST');
  assert.equal(posts[0].opts.headers['Content-Type'], 'application/json');
  assert.ok(posts[0].opts.signal);
  assert.equal(posts[0].body.installId, settings.telemetryId);
  assert.equal(posts[0].body.player, 'Steve');
  assert.equal(posts[0].body.launcher, 'electron');
  assert.deepEqual(posts[0].body.data, { prepMs: 42, solo: true });
  assert.deepEqual(telemetry.validatePayload(posts[0].body), { ok: true });
  // same id at the next start (kept in settings)
  telemetry.configure({ serverUrl: 'https://admin.test/', version: '1.5.1', loadSettings: () => settings, saveSettings: () => { throw new Error('no'); }, fetchImpl });
  await telemetry.track('start', {});
  assert.equal(posts[1].body.installId, posts[0].body.installId);
  // network down / throwing fetch / throwing getPlayer: resolves anyway, flush is bounded
  telemetry.configure({ serverUrl: 'https://admin.test/', version: '1.5.1', loadSettings: () => settings, saveSettings: () => {}, getPlayer: () => { throw new Error('x'); }, fetchImpl: async () => { throw new Error('offline'); } });
  await telemetry.track('error', { code: 'play_failed' });
  const t = Date.now();
  await telemetry.flush(200);
  assert.ok(Date.now() - t < 1000);
  telemetry.reset();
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
