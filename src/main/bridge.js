// Bridge to the Rust launcher (from 2.0.0). The Electron launcher is replaced by a single Rust binary, and
// players must not reinstall anything: this file arrives as a normal file update (updater.js), then on the next
// start it downloads the Rust binary of the same release, hands it the Microsoft account, puts it in place of
// the installed launcher and starts it. Any failure before the swap leaves the Electron launcher working as before
// (it stays the fallback) and the migration is tried again at a later start (at most once per hour).
//
// Only from 2.0.0 (the first release that ships the Rust launcher): older versions never migrate.
//
// What the Rust binary must understand (see launcher-rs/):
//   --version          prints its version (CARGO_PKG_VERSION, e.g. "2.0.0" or "2.0.0-dev") on stdout and exits 0,
//                      no window. Run before the swap: a binary that cannot run here (missing DLL, too old glibc)
//                      is never put in place.
//   --import-account   reads one line of JSON on stdin: {"name","uuid","loginAt","refreshToken"} (loginAt can be
//                      null), saves the account its own way, exits 0 on success. No window.
//   --migrated         normal start right after the migration. It must clean what is left behind (see below), and
//                      must not exit with a non-zero code in its first seconds (that rolls the migration back).
// Files left behind for the Rust side to clean:
//   Windows: "<install dir>\ATM Launcher.exe.old" (the Electron exe, locked until this process exits), possibly
//            "<install dir>\ATM Launcher.exe.new" (interrupted swap), and the rest of the Electron install
//            (resources\, locales\, *.dll, *.pak, "Uninstall ATM Launcher.exe" + its registry entry).
//   Linux:   "<AppImage>.old" (hard link to / copy of the Electron AppImage), possibly ".<AppImage name>.migrating-<pid>".
//   Both:    <userData>/rust-migration/ (downloaded binary, bridge.log, bridge.lock), <userData>/app/ (Electron file
//            updates), account.json (Electron-encrypted account, kept so the Electron fallback still works).
const crypto = require('crypto');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { spawn } = require('child_process');
const { isNewer } = require('./semver');

const ASSETS = { win32: 'atm-launcher-windows.exe', linux: 'atm-launcher-linux' };
const FIRST_RUST_VERSION = '2.0.0'; // 2.0.0-dev (its beta) included
const RETRY_AFTER_MS = 60 * 60_000;
const BLOCKED_RETRY_AFTER_MS = 24 * 60 * 60_000; // install folder not writable: retried once a day, silently
const IMPORT_TIMEOUT_MS = 30_000;
const PROBE_TIMEOUT_MS = 10_000;
const START_WATCH_MS = 4000; // the Rust launcher must still run (or have exited 0) this long after --migrated
const LOCK_STALE_MS = 15 * 60_000;
const GITHUB_TIMEOUT_MS = 15_000;
const STALL_TIMEOUT_MS = 60_000; // a download that receives nothing for this long is given up (never stuck)
const MIGRATION_DIR = 'rust-migration';
const WINDOWS_EXE = 'ATM Launcher.exe'; // the installed Electron exe (NSIS perUser install), replaced in place

// ---------------------------------------------------------------------------
// Pure parts (tested by tools/test-bridge.js)
// ---------------------------------------------------------------------------

/** Name of the Rust binary asset for this OS, or null when there is none (macOS). */
const assetName = (platform) => ASSETS[platform] || null;

/** Whether this version ships the Rust launcher (2.0.0 and its beta 2.0.0-dev, and later). */
const isRustEra = (version) => isNewer(version, '1.999.999');

/**
 * Tag of the running version's release, only that one: package.json already carries "-dev" for betas, and an
 * official player must never get the beta binary (the Rust launcher would then treat them as a beta player).
 */
function candidateTags(version) {
  const v = String(version).replace(/^v/, '');
  return [`v${v}`];
}

/**
 * Picks the release matching `version` that has the Rust binary for `platform` and its .sha256.
 * Returns { release, binary, checksum } (GitHub asset objects) or null.
 */
function pickRelease(releases, version, platform) {
  const name = assetName(platform);
  if (!name) return null;
  for (const tag of candidateTags(version)) {
    const release = (releases || []).find((r) => r && !r.draft && r.tag_name === tag);
    if (!release) continue;
    const assets = release.assets || [];
    const binary = assets.find((a) => a.name === name);
    const checksum = assets.find((a) => a.name === `${name}.sha256`);
    if (binary && checksum) return { release, binary, checksum };
  }
  return null;
}

/** Reads "<hex>  <name>" (sha256sum format, also "<hex> *<name>" or just "<hex>"). Throws when invalid. */
function parseSha256(text, name) {
  const line = String(text || '').split(/\r?\n/).map((l) => l.trim()).find(Boolean) || '';
  const match = /^([0-9a-fA-F]{64})(?:\s+\*?(.+))?$/.exec(line);
  if (!match) throw new Error('Somme SHA-256 du nouveau launcher illisible.');
  if (name && match[2] && match[2].trim() !== name) throw new Error(`Somme SHA-256 pour un autre fichier (${match[2].trim()}).`);
  return match[1].toLowerCase();
}

/**
 * Whether this start should try the migration. Returns { ok, reason }.
 * ctx = { platform, isPackaged, version, env, settings, now, isOldApp }
 */
function shouldMigrate({ platform, isPackaged, version, env = {}, settings = {}, now = Date.now(), isOldApp = false }) {
  const forced = env.ATM_FORCE_BRIDGE === '1';
  if (!isPackaged && !forced) return { ok: false, reason: 'dev run (set ATM_FORCE_BRIDGE=1)' };
  if (!isRustEra(version)) return { ok: false, reason: `version ${version} is older than ${FIRST_RUST_VERSION}` };
  if (!assetName(platform)) return { ok: false, reason: `no Rust launcher for ${platform}` };
  if (isOldApp) return { ok: false, reason: 'old ModdedQC app (gets the installer first)' };
  if (platform === 'linux' && !env.APPIMAGE && !forced) return { ok: false, reason: 'not an AppImage' };
  const failedAt = Number(settings.rustMigrationFailedAt) || 0;
  const wait = settings.rustMigrationBlocked ? BLOCKED_RETRY_AFTER_MS : RETRY_AFTER_MS;
  if (failedAt && now - failedAt >= 0 && now - failedAt < wait) {
    return { ok: false, reason: settings.rustMigrationBlocked ? `blocked (${settings.rustMigrationBlocked}), retried once a day` : 'failed less than an hour ago' };
  }
  return { ok: true, reason: null };
}

/** Error codes meaning "this folder can't be written by this user" (e.g. installed in C:\Program Files). */
const isPermissionError = (err) => !!err && ['EPERM', 'EACCES', 'EROFS'].includes(err.code);

/** Failures that won't go away within the hour (folder not writable, build that can't run on this machine). */
const isLastingFailure = (err) => isPermissionError(err) || (!!err && err.code === 'EPROBE');

/** Whether files can be created and renamed in `dir` (checked before showing anything). Throws nothing. */
function canWriteDir(dir, { fsImpl = fs, pid = process.pid } = {}) {
  const probe = path.join(dir, `.atm-write-test-${pid}`);
  try {
    fsImpl.writeFileSync(probe, '');
    fsImpl.renameSync(probe, `${probe}.renamed`);
    fsImpl.rmSync(`${probe}.renamed`, { force: true });
    return { ok: true, error: null };
  } catch (err) {
    try {
      fsImpl.rmSync(probe, { force: true });
    } catch {
      // nothing more to do
    }
    return { ok: false, error: err };
  }
}

/** Blocking sleep for the short retry loops of the swap (renames refused while an antivirus scans the file). */
const sleepSync = (ms) => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);

/** fn(), retried a few times with a short backoff (Windows: a file just written is often held by Defender). */
function retrySync(fn, { attempts = 5, delayMs = 200 } = {}) {
  for (let i = 1; ; i++) {
    try {
      return fn();
    } catch (err) {
      if (i >= attempts || err.code === 'ENOENT') throw err;
      sleepSync(delayMs * i);
    }
  }
}

const sha256FileSync = (file, fsImpl = fs) => crypto.createHash('sha256').update(fsImpl.readFileSync(file)).digest('hex');

/**
 * Windows: puts the Rust exe in place of the running Electron exe (Windows allows renaming a running exe).
 * The exe is first copied next to it as "<exe>.new" and checked, then two same-folder renames swap them, so the
 * shortcut target is never a half-written file. Either completes, or throws with everything as it was.
 * Returns { target, rollback() }.
 */
function swapWindows({ execPath, newBinary, expectedSha256 = null, fsImpl = fs, retry = {} }) {
  const old = `${execPath}.old`;
  const next = `${execPath}.new`;
  const removeNext = () => {
    try {
      retrySync(() => fsImpl.rmSync(next, { force: true }), retry);
    } catch {
      // left for the Rust side to clean; the install itself is fine
    }
  };
  // Leftovers of an earlier attempt; throws if they can't go (nothing changed yet).
  fsImpl.rmSync(old, { force: true });
  fsImpl.rmSync(next, { force: true });
  try {
    fsImpl.copyFileSync(newBinary, next);
    if (expectedSha256 && sha256FileSync(next, fsImpl) !== expectedSha256) throw new Error('Copie du nouveau launcher corrompue.');
  } catch (err) {
    removeNext();
    throw err;
  }
  try {
    fsImpl.renameSync(execPath, old); // fails cleanly (EPERM) when the folder is not writable
  } catch (err) {
    removeNext();
    throw err;
  }
  try {
    retrySync(() => fsImpl.renameSync(next, execPath), retry);
  } catch (err) {
    retrySync(() => fsImpl.renameSync(old, execPath), retry); // execPath was never created: this just undoes the first rename
    removeNext();
    throw err;
  }
  return {
    target: execPath,
    rollback() {
      // Rust exe -> .new (out of the way), Electron exe back; renames only, retried while a scanner holds a handle.
      retrySync(() => fsImpl.renameSync(execPath, next), retry);
      retrySync(() => fsImpl.renameSync(old, execPath), retry);
      removeNext();
    },
  };
}

/**
 * Linux: writes the binary next to the AppImage, keeps the AppImage as "<AppImage>.old" (hard link, or a copy on
 * file systems without them), then renames the binary over it (atomic; the running AppImage keeps its mounted copy).
 * Either completes, or throws with the AppImage untouched. Returns { target, rollback() }.
 */
function swapLinux({ appImage, newBinary, fsImpl = fs, pid = process.pid }) {
  if (!appImage) throw new Error("Pas lancé depuis un AppImage: migration annulée.");
  const dir = path.dirname(appImage);
  const prefix = `.${path.basename(appImage)}.migrating-`;
  const tmp = path.join(dir, `${prefix}${pid}`);
  const old = `${appImage}.old`;
  // Temp files of earlier attempts that crashed mid-copy.
  try {
    for (const entry of fsImpl.readdirSync(dir)) if (entry.startsWith(prefix)) fsImpl.rmSync(path.join(dir, entry), { force: true });
  } catch {
    // not worth failing for
  }
  try {
    fsImpl.copyFileSync(newBinary, tmp);
    fsImpl.chmodSync(tmp, 0o755);
    fsImpl.rmSync(old, { force: true });
    try {
      fsImpl.linkSync(appImage, old);
    } catch {
      fsImpl.copyFileSync(appImage, old);
    }
    fsImpl.renameSync(tmp, appImage);
  } catch (err) {
    for (const file of [tmp, old]) {
      try {
        fsImpl.rmSync(file, { force: true });
      } catch {
        // nothing more to do
      }
    }
    throw err;
  }
  return {
    target: appImage,
    rollback() {
      fsImpl.renameSync(old, appImage);
    },
  };
}

/**
 * Hands the account to the Rust binary: `<binary> --import-account`, one JSON line on stdin, exit code 0 = saved.
 * Rejects on any other outcome (exit code, crash, timeout).
 */
function importAccount(binary, account, { spawnImpl = spawn, timeoutMs = IMPORT_TIMEOUT_MS } = {}) {
  return new Promise((resolve, reject) => {
    let child;
    try {
      child = spawnImpl(binary, ['--import-account'], { stdio: ['pipe', 'ignore', 'pipe'], windowsHide: true });
    } catch (err) {
      reject(err);
      return;
    }
    let stderr = '';
    let done = false;
    const finish = (err) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      if (err) reject(err);
      else resolve();
    };
    const timer = setTimeout(() => {
      child.kill();
      finish(new Error(`--import-account ne répond pas après ${Math.round(timeoutMs / 1000)} s`));
    }, timeoutMs);
    child.stderr?.on('data', (chunk) => {
      stderr = (stderr + chunk).slice(-2000);
    });
    child.on('error', finish);
    child.on('exit', (code, signal) =>
      finish(code === 0 ? null : new Error(`--import-account a échoué (code ${code ?? signal})${stderr ? `: ${stderr.trim()}` : ''}`)),
    );
    child.stdin.on('error', () => {}); // the binary may exit before reading: its exit code says what happened
    const payload = { name: account.name, uuid: account.uuid, loginAt: account.loginAt ?? null, refreshToken: account.refreshToken };
    child.stdin.end(JSON.stringify(payload) + '\n');
  });
}

/**
 * Checks that the downloaded binary really runs on this machine: `<binary> --version` must exit 0 and print the
 * running version. Catches what the 'spawn' event can't (missing DLL 0xC0000135, "GLIBC_2.xx not found", ...).
 */
function probeBinary(binary, version, { spawnImpl = spawn, timeoutMs = PROBE_TIMEOUT_MS } = {}) {
  return new Promise((resolve, reject) => {
    let child;
    try {
      child = spawnImpl(binary, ['--version'], { stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true });
    } catch (err) {
      reject(err);
      return;
    }
    let out = '';
    let done = false;
    const finish = (err) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      if (err) reject(err);
      else resolve(out.trim());
    };
    const timer = setTimeout(() => {
      child.kill();
      finish(new Error(`--version ne répond pas après ${Math.round(timeoutMs / 1000)} s`));
    }, timeoutMs);
    child.stdout?.on('data', (chunk) => {
      out = (out + chunk).slice(-2000);
    });
    child.stderr?.on('data', (chunk) => {
      out = (out + chunk).slice(-2000);
    });
    child.on('error', finish);
    child.on('exit', (code, signal) => {
      if (code !== 0) {
        const err = new Error(`Le nouveau launcher ne démarre pas sur ce PC (code ${code ?? signal})${out ? `: ${out.trim()}` : ''}`);
        err.code = 'EPROBE'; // this machine can't run this build: retried once a day, not every hour
        return finish(err);
      }
      const want = String(version).replace(/^v/, '');
      if (!new RegExp(`(^|[^0-9A-Za-z.-])${want.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}($|[^0-9A-Za-z.-])`).test(out)) {
        return finish(new Error(`Le nouveau launcher n'est pas la version ${want} (${out.trim() || 'rien affiché'}).`));
      }
      finish(null);
    });
  });
}

/**
 * Waits until a detached child has really started, then watches it for `watchMs`: an exit with a non-zero code
 * (or a signal) in that time means it can't run, and rejects. Still running, or exited 0, resolves.
 */
function waitForStart(child, { spawnMs = 5000, watchMs = START_WATCH_MS } = {}) {
  return new Promise((resolve, reject) => {
    let done = false;
    const finish = (err) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      if (err) reject(err);
      else resolve();
    };
    // Without a 'spawn' event (old runtimes) the watch starts right away.
    let timer = setTimeout(() => finish(null), spawnMs + watchMs);
    child.once('spawn', () => {
      clearTimeout(timer);
      timer = setTimeout(() => finish(null), watchMs);
    });
    child.once('error', finish);
    child.once('exit', (code, signal) =>
      finish(code === 0 ? null : new Error(`Le nouveau launcher s'est arrêté au démarrage (code ${code ?? signal}).`)),
    );
  });
}

/**
 * One bridge at a time (double-click during the migration): a lock file in rust-migration/, considered stale after
 * LOCK_STALE_MS (crashed attempt). Returns release() or null when another bridge holds it.
 */
function acquireLock(dir, { fsImpl = fs, now = Date.now() } = {}) {
  const file = path.join(dir, 'bridge.lock');
  fsImpl.mkdirSync(dir, { recursive: true });
  for (let attempt = 0; attempt < 2; attempt++) {
    try {
      fsImpl.writeFileSync(file, String(process.pid), { flag: 'wx' });
      return () => {
        try {
          fsImpl.rmSync(file, { force: true });
        } catch {
          // stale after LOCK_STALE_MS anyway
        }
      };
    } catch (err) {
      if (err.code !== 'EEXIST') throw err;
      let age = 0;
      try {
        age = now - fsImpl.statSync(file).mtimeMs;
      } catch {
        continue; // released in between
      }
      if (age < LOCK_STALE_MS) return null;
      fsImpl.rmSync(file, { force: true });
    }
  }
  return null;
}

const withTimeout = (promise, ms, message) => {
  let timer;
  return Promise.race([promise, new Promise((_, reject) => (timer = setTimeout(() => reject(new Error(message)), ms)))]).finally(() =>
    clearTimeout(timer),
  );
};

/**
 * The migration itself, with everything injected (Electron-free, so it can be tested).
 * ctx = { platform, version, repo, userData, execPath, env, github(url) -> fetch Response, githubApi,
 *         download(tasks, onProgress), sha256File(file), loadAccount(), spawnImpl, fsImpl, send(state), log(msg) }
 * Resolves with { target } once the Rust launcher runs; throws (with the Electron install untouched) otherwise.
 */
async function migrateCore(ctx) {
  const { platform, version, repo, userData, execPath, env = {}, github, githubApi, download, sha256File, loadAccount } = ctx;
  const spawnImpl = ctx.spawnImpl || spawn;
  const fsImpl = ctx.fsImpl || fs;
  const send = ctx.send || (() => {});
  const log = ctx.log || (() => {});
  const name = assetName(platform);
  if (!name) throw new Error(`Pas de nouveau launcher pour ${platform}.`);
  if (!repo) throw new Error('updateRepo manquant dans launcher.config.json.');
  // Only the installed launcher is replaced, never electron.exe of a dev checkout (ATM_FORCE_BRIDGE=1).
  if (platform === 'win32' && path.basename(String(execPath)).toLowerCase() !== WINDOWS_EXE.toLowerCase()) {
    throw new Error(`Pas lancé depuis "${WINDOWS_EXE}" (${execPath}): migration annulée.`);
  }

  // b. The release of the running version and its Rust binary.
  send({ phase: 'preparing', version });
  const releases = [];
  for (const tag of candidateTags(version)) {
    try {
      // The timeout covers the body too, not only the headers.
      const body = (async () => (await github(`${githubApi}/repos/${repo}/releases/tags/${tag}`)).json())();
      releases.push(await withTimeout(body, GITHUB_TIMEOUT_MS, 'GitHub ne répond pas'));
    } catch (err) {
      log(`release ${tag}: ${err.message}`);
    }
  }
  const found = pickRelease(releases, version, platform);
  if (!found) throw new Error(`Nouveau launcher introuvable dans la version ${version}.`);
  log(`release ${found.release.tag_name}, asset ${name}`);

  const checksumText = (async () => (await github(found.checksum.browser_download_url)).text())();
  const expected = parseSha256(await withTimeout(checksumText, GITHUB_TIMEOUT_MS, 'GitHub ne répond pas'), name);

  const dir = path.join(userData, MIGRATION_DIR);
  fsImpl.mkdirSync(dir, { recursive: true });
  const binary = path.join(dir, name);
  const task = { url: found.binary.browser_download_url, dest: binary, size: found.binary.size, executable: platform !== 'win32' };
  const info = { version, channel: found.release.prerelease ? 'beta' : 'official', filesChanged: 1, filesTotal: 1, fullInstaller: true };
  for (let attempt = 1; ; attempt++) {
    await download([task], (state) => send({ ...info, ...state }));
    if ((await sha256File(binary)) === expected) break;
    fsImpl.rmSync(binary, { force: true }); // a leftover of the same size, or a corrupted download
    if (attempt >= 2) throw new Error('Nouveau launcher corrompu (SHA-256 différent), réessaie plus tard.');
  }
  if (platform !== 'win32') fsImpl.chmodSync(binary, 0o755);
  send({ ...info, phase: 'installing' });

  // The binary must really run here before anything is replaced (missing DLL, too old glibc, ...).
  const probed = await probeBinary(binary, version, { spawnImpl, timeoutMs: ctx.probeTimeoutMs || PROBE_TIMEOUT_MS });
  log(`probe ok: ${probed}`);

  // c. The account (best effort: without it the player just logs in again in the new launcher).
  let account = null;
  try {
    account = loadAccount();
  } catch (err) {
    log(`account: ${err.message}`);
  }
  if (account?.refreshToken) {
    try {
      await importAccount(binary, account, { spawnImpl, timeoutMs: ctx.importTimeoutMs || IMPORT_TIMEOUT_MS });
      log('account imported');
    } catch (err) {
      log(`account import failed (the player will log in again): ${err.message}`);
    }
  } else {
    log('no saved account');
  }

  // d. Swap. Anything thrown here leaves the Electron launcher as it was.
  const swap =
    platform === 'win32'
      ? swapWindows({ execPath, newBinary: binary, expectedSha256: expected, fsImpl, retry: ctx.retry })
      : swapLinux({ appImage: env.APPIMAGE, newBinary: binary, fsImpl });
  log(`swapped ${swap.target}`);

  // e. Start the Rust launcher. If it can't start, or stops at once with an error, put the Electron launcher back.
  // cwd: the install folder on Windows (what the shortcut uses), the home folder on Linux (never Electron's cwd).
  send({ phase: 'restarting', version });
  try {
    const cwd = platform === 'win32' ? path.dirname(swap.target) : ctx.homeDir || os.homedir();
    const child = spawnImpl(swap.target, ['--migrated'], { detached: true, stdio: 'ignore', windowsHide: false, cwd });
    await waitForStart(child, { spawnMs: ctx.spawnWaitMs ?? 5000, watchMs: ctx.startWatchMs ?? START_WATCH_MS });
    child.unref();
  } catch (err) {
    log(`start failed: ${err.message}`);
    if (swap.rollback) {
      try {
        swap.rollback();
        log('rolled back');
      } catch (rollbackErr) {
        log(`rollback failed: ${rollbackErr.message}`);
      }
    }
    throw err;
  }
  return { target: swap.target };
}

// ---------------------------------------------------------------------------
// Electron side (called from main.js)
// ---------------------------------------------------------------------------

/**
 * Runs the migration if this start should. Returns true when the Rust launcher took over (the app is quitting),
 * false to go on with the normal Electron launcher.
 * deps = { version, repo, loadSettings(), saveSettings(partial), createWindow() -> BrowserWindow (updater.html) }
 */
async function maybeMigrate({ version, repo, loadSettings, saveSettings, createWindow }) {
  // Electron-only modules are loaded here so the pure parts above work in plain Node (tools/test-bridge.js).
  const { app } = require('electron');
  const auth = require('./auth');
  const legacy = require('./legacy');
  const updater = require('./updater');
  const control = require('./control');
  const { downloadAll, sha256File } = require('./download');
  const { progressTracker } = require('./progress');

  const check = shouldMigrate({
    platform: process.platform,
    isPackaged: app.isPackaged,
    version,
    env: process.env,
    settings: loadSettings(),
    isOldApp: legacy.isOldApp(),
  });
  if (!check.ok) {
    console.log(`Passage au nouveau launcher ignoré: ${check.reason}`);
    return false;
  }

  const userData = app.getPath('userData');
  const logFile = path.join(userData, MIGRATION_DIR, 'bridge.log');
  const log = (msg) => {
    console.log(`[bridge] ${msg}`);
    try {
      fs.mkdirSync(path.dirname(logFile), { recursive: true });
      fs.appendFileSync(logFile, `${new Date().toISOString()} ${msg}\n`);
    } catch {
      // logging is never a reason to fail
    }
  };
  // The folder whose launcher gets replaced must be writable by this user (not e.g. C:\Program Files chosen in the
  // installer): checked before showing anything, retried silently once a day.
  const installDir = path.dirname(process.platform === 'win32' ? process.execPath : process.env.APPIMAGE || process.execPath);
  const writable = canWriteDir(installDir);
  if (!writable.ok) {
    log(`blocked: ${installDir} is not writable (${writable.error?.code || writable.error?.message})`);
    try {
      saveSettings({ rustMigrationFailedAt: Date.now(), rustMigrationBlocked: 'install-dir-not-writable' });
    } catch {
      // tried again at the next start
    }
    return false;
  }

  let releaseLock;
  try {
    releaseLock = acquireLock(path.join(userData, MIGRATION_DIR));
  } catch (err) {
    log(`lock: ${err.message}`);
    return false;
  }
  if (!releaseLock) {
    console.log('Passage au nouveau launcher ignoré: déjà en cours dans une autre fenêtre');
    return false;
  }
  log(`start: version ${version}, ${process.platform}, ${process.execPath}`);

  let win;
  try {
    win = createWindow();
    await withTimeout(new Promise((resolve) => win.webContents.once('did-finish-load', resolve)), 10_000, 'window').catch(() => {
      log('update window did not finish loading in 10 s, going on without it');
    });
  } catch (err) {
    releaseLock();
    if (win && !win.isDestroyed()) win.close();
    log(`window: ${err.message}`);
    return false;
  }
  const send = (state) => !win.isDestroyed() && win.webContents.send('updater-state', { current: version, migration: true, ...state });

  // Downloads use the installation's cancel switch: a download that stalls is cancelled instead of hanging forever.
  control.begin();
  let lastProgress = Date.now();
  let downloading = false;
  const watchdog = setInterval(() => {
    if (downloading && Date.now() - lastProgress > STALL_TIMEOUT_MS) control.cancel();
  }, 5000);

  try {
    await migrateCore({
      platform: process.platform,
      version,
      repo,
      userData,
      execPath: process.execPath,
      env: process.env,
      github: updater.github,
      githubApi: updater.GITHUB_API,
      download: async (tasks, onProgress) => {
        lastProgress = Date.now();
        downloading = true;
        try {
          await downloadAll(
            tasks,
            progressTracker((state) => {
              lastProgress = Date.now();
              onProgress(state);
            }),
          );
        } finally {
          downloading = false;
        }
      },
      sha256File,
      loadAccount: auth.loadAccount,
      send,
      log,
    });
    log('done, quitting Electron');
    try {
      saveSettings({ rustMigrationFailedAt: null, rustMigrationBlocked: null, rustMigratedAt: Date.now() });
    } catch {
      // not needed by the Rust launcher
    }
    await new Promise((resolve) => setTimeout(resolve, 500));
    releaseLock(); // app.exit() doesn't run the finally below
    app.exit(0);
    return true;
  } catch (err) {
    if (err.cancelled) err = new Error('Le téléchargement du nouveau launcher est bloqué.'); // stall watchdog
    log(`failed: ${err.message}`);
    try {
      // A lasting failure (folder not writable, build that can't run here) is retried once a day, not every hour.
      saveSettings({ rustMigrationFailedAt: Date.now(), rustMigrationBlocked: isLastingFailure(err) ? err.code : null });
    } catch {
      // can't remember it: it is tried again at the next start
    }
    send({ phase: 'error', message: err.message });
    await new Promise((resolve) => setTimeout(resolve, 2500));
    return false;
  } finally {
    clearInterval(watchdog);
    control.end();
    releaseLock();
    if (!win.isDestroyed()) win.close();
  }
}

module.exports = {
  assetName,
  isRustEra,
  candidateTags,
  pickRelease,
  parseSha256,
  shouldMigrate,
  swapWindows,
  swapLinux,
  canWriteDir,
  isPermissionError,
  isLastingFailure,
  acquireLock,
  importAccount,
  probeBinary,
  waitForStart,
  migrateCore,
  maybeMigrate,
  RETRY_AFTER_MS,
  BLOCKED_RETRY_AFTER_MS,
};
