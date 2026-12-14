// Bridge to the Rust launcher (from 2.0.0). The Electron launcher is replaced by a single Rust binary, and
// players must not reinstall anything: this file arrives as a normal file update (updater.js), then on the next
// start it downloads the Rust binary of the same release, hands it the Microsoft account, puts it in place of
// the installed launcher and starts it. Any failure before the swap leaves the Electron launcher working as before
// (it stays the fallback) and the migration is tried again at a later start (at most once per hour).
//
// What the Rust binary must understand (see launcher-rs/):
//   --import-account   reads one line of JSON on stdin: {"name","uuid","loginAt","refreshToken"} (loginAt can be
//                      null), saves the account its own way, exits 0 on success. No window.
//   --migrated         normal start right after the migration. It must clean what is left behind (see below).
// Files left behind for the Rust side to clean:
//   Windows: "<install dir>\ATM Launcher.exe.old" (the Electron exe, locked until this process exits) and the rest
//            of the Electron install (resources\, locales\, *.dll, *.pak, "Uninstall ATM Launcher.exe" + its registry entry).
//   Both:    <userData>/rust-migration/ (downloaded binary + bridge.log), <userData>/app/ (Electron file updates),
//            account.json (Electron-encrypted account, kept so the Electron fallback still works).
const fs = require('fs');
const path = require('path');
const { spawn } = require('child_process');

const ASSETS = { win32: 'atm-launcher-windows.exe', linux: 'atm-launcher-linux' };
const RETRY_AFTER_MS = 60 * 60_000;
const IMPORT_TIMEOUT_MS = 30_000;
const GITHUB_TIMEOUT_MS = 15_000;
const STALL_TIMEOUT_MS = 60_000; // a download that receives nothing for this long is given up (never stuck)
const MIGRATION_DIR = 'rust-migration';
const WINDOWS_EXE = 'ATM Launcher.exe'; // the installed Electron exe (NSIS perUser install), replaced in place

// ---------------------------------------------------------------------------
// Pure parts (tested by tools/test-bridge.js)
// ---------------------------------------------------------------------------

/** Name of the Rust binary asset for this OS, or null when there is none (macOS). */
const assetName = (platform) => ASSETS[platform] || null;

/** Tags to look for: the running version's own release first, then its beta ("2.0.0" -> v2.0.0, v2.0.0-dev). */
function candidateTags(version) {
  const v = String(version).replace(/^v/, '');
  return v.endsWith('-dev') ? [`v${v}`] : [`v${v}`, `v${v}-dev`];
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
 * ctx = { platform, isPackaged, env, settings, now, isOldApp }
 */
function shouldMigrate({ platform, isPackaged, env = {}, settings = {}, now = Date.now(), isOldApp = false }) {
  const forced = env.ATM_FORCE_BRIDGE === '1';
  if (!isPackaged && !forced) return { ok: false, reason: 'dev run (set ATM_FORCE_BRIDGE=1)' };
  if (!assetName(platform)) return { ok: false, reason: `no Rust launcher for ${platform}` };
  if (isOldApp) return { ok: false, reason: 'old ModdedQC app (gets the installer first)' };
  if (platform === 'linux' && !env.APPIMAGE && !forced) return { ok: false, reason: 'not an AppImage' };
  const failedAt = Number(settings.rustMigrationFailedAt) || 0;
  if (failedAt && now - failedAt >= 0 && now - failedAt < RETRY_AFTER_MS) return { ok: false, reason: 'failed less than an hour ago' };
  return { ok: true, reason: null };
}

/**
 * Windows: puts the Rust exe in place of the running Electron exe (Windows allows renaming a running exe).
 * Either completes, or throws with everything as it was. Returns { target, rollback() }.
 */
function swapWindows({ execPath, newBinary, fsImpl = fs }) {
  const old = `${execPath}.old`;
  fsImpl.rmSync(old, { force: true }); // left by an earlier attempt; throws if it can't go (nothing changed yet)
  fsImpl.renameSync(execPath, old);
  try {
    fsImpl.copyFileSync(newBinary, execPath);
  } catch (err) {
    try {
      fsImpl.rmSync(execPath, { force: true });
    } catch {
      // a half-written copy that can't be removed: the rename back below fails and says so
    }
    fsImpl.renameSync(old, execPath);
    throw err;
  }
  return {
    target: execPath,
    rollback() {
      fsImpl.rmSync(execPath, { force: true });
      fsImpl.renameSync(old, execPath);
    },
  };
}

/**
 * Linux: writes the binary next to the AppImage, then renames it over it (atomic; the running AppImage keeps its
 * mounted copy). Either completes, or throws with the AppImage untouched. Returns { target, rollback: null }.
 */
function swapLinux({ appImage, newBinary, fsImpl = fs, pid = process.pid }) {
  if (!appImage) throw new Error("Pas lancé depuis un AppImage: migration annulée.");
  const tmp = path.join(path.dirname(appImage), `.${path.basename(appImage)}.migrating-${pid}`);
  try {
    fsImpl.copyFileSync(newBinary, tmp);
    fsImpl.chmodSync(tmp, 0o755);
    fsImpl.renameSync(tmp, appImage);
  } catch (err) {
    try {
      fsImpl.rmSync(tmp, { force: true });
    } catch {
      // nothing more to do
    }
    throw err;
  }
  return { target: appImage, rollback: null };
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

/** Waits until a detached child has really started (or failed to). */
function waitForSpawn(child, ms = 5000) {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(resolve, ms); // old behaviour without a 'spawn' event: assume it started
    child.once('spawn', () => {
      clearTimeout(timer);
      resolve();
    });
    child.once('error', (err) => {
      clearTimeout(timer);
      reject(err);
    });
  });
}

const withTimeout = (promise, ms, message) =>
  Promise.race([promise, new Promise((_, reject) => setTimeout(() => reject(new Error(message)), ms))]);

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
      const res = await withTimeout(github(`${githubApi}/repos/${repo}/releases/tags/${tag}`), GITHUB_TIMEOUT_MS, 'GitHub ne répond pas');
      releases.push(await res.json());
    } catch (err) {
      log(`release ${tag}: ${err.message}`);
    }
  }
  const found = pickRelease(releases, version, platform);
  if (!found) throw new Error(`Nouveau launcher introuvable dans la version ${version}.`);
  log(`release ${found.release.tag_name}, asset ${name}`);

  const checksumRes = await withTimeout(github(found.checksum.browser_download_url), GITHUB_TIMEOUT_MS, 'GitHub ne répond pas');
  const expected = parseSha256(await checksumRes.text(), name);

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
      ? swapWindows({ execPath, newBinary: binary, fsImpl })
      : swapLinux({ appImage: env.APPIMAGE, newBinary: binary, fsImpl });
  log(`swapped ${swap.target}`);

  // e. Start the Rust launcher. If it can't even start, put the Electron exe back (Windows).
  send({ phase: 'restarting', version });
  try {
    const child = spawnImpl(swap.target, ['--migrated'], { detached: true, stdio: 'ignore', windowsHide: false });
    await waitForSpawn(child, ctx.spawnWaitMs);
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
  log(`start: version ${version}, ${process.platform}, ${process.execPath}`);

  const win = createWindow();
  await new Promise((resolve) => win.webContents.once('did-finish-load', resolve));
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
      saveSettings({ rustMigrationFailedAt: null, rustMigratedAt: Date.now() });
    } catch {
      // not needed by the Rust launcher
    }
    await new Promise((resolve) => setTimeout(resolve, 500));
    app.exit(0);
    return true;
  } catch (err) {
    if (err.cancelled) err = new Error('Le téléchargement du nouveau launcher est bloqué.'); // stall watchdog
    log(`failed: ${err.message}`);
    try {
      saveSettings({ rustMigrationFailedAt: Date.now() });
    } catch {
      // can't remember it: it is tried again at the next start
    }
    send({ phase: 'error', message: err.message });
    await new Promise((resolve) => setTimeout(resolve, 2500));
    return false;
  } finally {
    clearInterval(watchdog);
    control.end();
    if (!win.isDestroyed()) win.close();
  }
}

module.exports = {
  assetName,
  candidateTags,
  pickRelease,
  parseSha256,
  shouldMigrate,
  swapWindows,
  swapLinux,
  importAccount,
  migrateCore,
  maybeMigrate,
  RETRY_AFTER_MS,
};
