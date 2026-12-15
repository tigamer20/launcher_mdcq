// Bridge to the Rust launcher (from 2.0.0). The Electron launcher is replaced by a single Rust binary, and
// players must not reinstall anything: this file arrives as a normal file update (updater.js), then on the next
// start it downloads the Rust binary of the same release, hands it the Microsoft account, puts it in place of
// the installed launcher and starts it. Any failure before the swap leaves the Electron launcher working as before
// (it stays the fallback) and the migration is tried again at a later start (at most once per hour).
//
// Two ways in:
//   - a 2.0.x Electron (file update of a Rust-era release) migrates to the Rust binary of its own release;
//   - from 1.5.1, an older Electron migrates directly ("one open"): when the startup update would install a Rust-era
//     release, it hands that over to the bridge instead (handoffTarget), which installs the newest official Rust
//     release (or the newest beta for players who accepted the beta). An official player never migrates while no
//     official 2.0 exists. 1.5.1 also tests the newest Rust build in the background once a day (probeCore), without
//     replacing anything, and reports the result (telemetry.js); the verified binary is kept for the migration.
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
const { Readable } = require('stream');
const { pipeline } = require('stream/promises');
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
const RELEASE_TAG = /^v\d+\.\d+\.\d+(-dev)?$/;
const PROBE_EVERY_MS = 24 * 60 * 60_000; // the same Rust build is tested at most once a day
const PROBE_CHECK_EVERY_MS = 6 * 60 * 60_000; // the release list is read at most every 6 hours for the test
const PROBE_DOWNLOAD_MAX_MS = 15 * 60_000; // a background download slower than this is given up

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

/** The Rust binary and its .sha256 in `release` for `platform`: { binary, checksum } or null. */
function rustAssets(release, platform) {
  const name = assetName(platform);
  if (!name || !release) return null;
  const assets = release.assets || [];
  const binary = assets.find((a) => a && a.name === name);
  const checksum = assets.find((a) => a && a.name === `${name}.sha256`);
  return binary && checksum ? { binary, checksum } : null;
}

/**
 * Newest release >= 2.0.0 that has the Rust binary of `platform` and its .sha256, among GitHub `releases`.
 * Official releases only, unless `beta` (then pre-releases too, except the one the player declined).
 * Returns { release, binary, checksum, version } or null.
 */
function pickMigrationTarget(releases, { platform, beta = false, declinedBeta = null } = {}) {
  let best = null;
  for (const release of Array.isArray(releases) ? releases : []) {
    if (!release || release.draft || !RELEASE_TAG.test(String(release.tag_name))) continue;
    const version = release.tag_name.slice(1);
    if (!isRustEra(version)) continue;
    const isBeta = Boolean(release.prerelease) || version.includes('-');
    if (isBeta && (!beta || version === declinedBeta)) continue;
    const assets = rustAssets(release, platform);
    if (!assets) continue;
    if (!best || isNewer(version, best.version)) best = { release, ...assets, version };
  }
  return best;
}

/**
 * One-open migration (running version < 2.0.0): the startup update found `target` (the release it would install,
 * official, or the beta the player accepted). When that is a Rust-era release, returns the release to migrate to
 * instead of installing the Electron files (newest official with the Rust binary, or newest beta for a beta target),
 * else null (normal update). A 2.0.x Electron keeps its own flow (bridge after the update, same release).
 */
function handoffTarget({ version, target, releases, platform, declinedBeta = null }) {
  if (isRustEra(version) || !target || !RELEASE_TAG.test(String(target.tag_name))) return null;
  if (!isRustEra(target.tag_name.slice(1))) return null;
  const beta = Boolean(target.prerelease) || target.tag_name.includes('-');
  return pickMigrationTarget(releases, { platform, beta, declinedBeta })?.release || null;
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
 * ctx = { platform, isPackaged, version, target, env, settings, now, isOldApp }
 * target: version of the release to migrate to when it is not the running one (one-open migration from < 2.0.0,
 * chosen by handoffTarget); without it, only a Rust-era version migrates (to its own release).
 */
function shouldMigrate({ platform, isPackaged, version, target = null, env = {}, settings = {}, now = Date.now(), isOldApp = false }) {
  const forced = env.ATM_FORCE_BRIDGE === '1';
  if (!isPackaged && !forced) return { ok: false, reason: 'dev run (set ATM_FORCE_BRIDGE=1)' };
  if (!isRustEra(target || version)) return { ok: false, reason: `version ${target || version} is older than ${FIRST_RUST_VERSION}` };
  if (settings.stayOnElectron) return { ok: false, reason: 'the player went back to the Electron launcher' };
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
/** Whether the process `pid` still runs (EPERM: it exists but belongs to someone else). */
function pidAlive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch (err) {
    return err.code === 'EPERM';
  }
}

function acquireLock(dir, { fsImpl = fs, now = Date.now(), isAlive = pidAlive } = {}) {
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
      let holder = 0;
      try {
        age = now - fsImpl.statSync(file).mtimeMs;
        holder = Number.parseInt(String(fsImpl.readFileSync(file, 'utf8')).trim(), 10);
      } catch {
        continue; // released in between
      }
      // The holder quit (e.g. the player closed the launcher during a background probe download): its finally
      // never ran, so the lock is stale now rather than after LOCK_STALE_MS.
      const holderGone = Number.isInteger(holder) && holder > 0 && holder !== process.pid && !isAlive(holder);
      if (age < LOCK_STALE_MS && !holderGone) return null;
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

/** Writes "<hex>  <name>" next to a verified binary (what the cache is checked against). Throws nothing. */
function writeSidecar(binary, sha256, fsImpl = fs) {
  try {
    fsImpl.writeFileSync(`${binary}.sha256`, `${sha256}  ${path.basename(binary)}\n`);
  } catch {
    // only a hint: the binary itself is hashed before being reused
  }
}

/**
 * Whether `binary` (downloaded earlier by the compatibility test or an interrupted migration) is the expected
 * build: its .sha256 next to it must name `expected`, and the file itself must hash to it. Throws nothing.
 */
async function cachedBinaryMatches(binary, expected, { sha256File, fsImpl = fs }) {
  try {
    if (!fsImpl.existsSync(binary)) return false;
    const side = parseSha256(fsImpl.readFileSync(`${binary}.sha256`, 'utf8'), path.basename(binary));
    if (side !== expected) return false;
    return (await sha256File(binary)) === expected;
  } catch {
    return false;
  }
}

/**
 * Background download for the compatibility test: streams `url` to `<dest>.part` while hashing it, then renames it
 * to `dest` only when its SHA-256 is `expected`. Independent from the installation's Pause/Annuler switch
 * (control.js), so it never interferes with a modpack installation. Gives up (throws, nothing left behind) when no
 * data comes for `stallMs`, after `maxMs` in all, or past `maxBytes`.
 */
async function downloadVerified({ url, dest, expected, maxBytes = 0, executable = false, fetchImpl = fetch, stallMs = STALL_TIMEOUT_MS, maxMs = PROBE_DOWNLOAD_MAX_MS }) {
  const tmp = `${dest}.part`;
  const aborter = new AbortController();
  let last = Date.now();
  const total = setTimeout(() => aborter.abort(new Error('Téléchargement trop lent')), maxMs);
  const stall = setInterval(() => {
    if (Date.now() - last > stallMs) aborter.abort(new Error('Téléchargement bloqué'));
  }, Math.max(10, Math.min(5000, stallMs / 2)));
  try {
    const res = await fetchImpl(url, { signal: aborter.signal, headers: { 'User-Agent': 'ATM-Launcher' } });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    await fs.promises.mkdir(path.dirname(dest), { recursive: true });
    const hash = crypto.createHash('sha256');
    let received = 0;
    const meter = async function* (source) {
      for await (const chunk of source) {
        last = Date.now();
        received += chunk.length;
        if (maxBytes && received > maxBytes) throw new Error('Fichier plus gros que prévu');
        hash.update(chunk);
        yield chunk;
      }
    };
    await pipeline(Readable.fromWeb(res.body), meter, fs.createWriteStream(tmp), { signal: aborter.signal });
    if (hash.digest('hex') !== expected) throw new Error('Nouveau launcher corrompu (SHA-256 différent).');
    if (executable) await fs.promises.chmod(tmp, 0o755);
    await fs.promises.rename(tmp, dest);
  } catch (err) {
    await fs.promises.rm(tmp, { force: true }).catch(() => {});
    throw aborter.signal.aborted && aborter.signal.reason instanceof Error ? aborter.signal.reason : err;
  } finally {
    clearTimeout(total);
    clearInterval(stall);
  }
}

/** Short reason for the telemetry: first line of the message, at most `max` characters. */
const shortReason = (err, max = 120) => String(err?.message || err || '').split(/\r?\n/)[0].trim().slice(0, max);

/**
 * The migration itself, with everything injected (Electron-free, so it can be tested).
 * ctx = { platform, version, release?, repo, userData, execPath, env, github(url) -> fetch Response, githubApi,
 *         download(tasks, onProgress), sha256File(file), loadAccount(), spawnImpl, fsImpl, send(state), log(msg),
 *         telemetry(event, data) }
 * release: the GitHub release to migrate to (one-open migration, see handoffTarget); without it, the release of
 * the running version. The outcome is reported with telemetry('migration', { target, outcome, step, reason }).
 * Resolves with { target } once the Rust launcher runs; throws (with the Electron install untouched) otherwise.
 */
async function migrateCore(ctx) {
  const { platform, version, repo, userData, execPath, env = {}, github, githubApi, download, sha256File, loadAccount } = ctx;
  const spawnImpl = ctx.spawnImpl || spawn;
  const fsImpl = ctx.fsImpl || fs;
  const send = ctx.send || (() => {});
  const log = ctx.log || (() => {});
  const targetVersion = ctx.release ? String(ctx.release.tag_name || '').replace(/^v/, '') : String(version).replace(/^v/, '');
  const report = (data) => {
    try {
      ctx.telemetry?.('migration', { target: targetVersion, ...data });
    } catch {
      // the report is never a reason to fail
    }
  };
  let step = 'check';
  let rolledBack = false;
  try {
    const result = await migrateSteps();
    report({ outcome: 'success' });
    return result;
  } catch (err) {
    const reason = err?.cancelled ? 'Téléchargement bloqué' : shortReason(err);
    report(rolledBack ? { outcome: 'rolled_back', step, reason } : { outcome: 'failed', step, reason });
    throw err;
  }

  async function migrateSteps() {
    const name = assetName(platform);
    if (!name) throw new Error(`Pas de nouveau launcher pour ${platform}.`);
    if (!repo) throw new Error('updateRepo manquant dans launcher.config.json.');
    // Only the installed launcher is replaced, never electron.exe of a dev checkout (ATM_FORCE_BRIDGE=1).
    if (platform === 'win32' && path.basename(String(execPath)).toLowerCase() !== WINDOWS_EXE.toLowerCase()) {
      throw new Error(`Pas lancé depuis "${WINDOWS_EXE}" (${execPath}): migration annulée.`);
    }

    // b. The release to migrate to and its Rust binary.
    step = 'release';
    send({ phase: 'preparing', version: targetVersion });
    let found;
    if (ctx.release) {
      // Chosen by handoffTarget: a Rust-era release; never a beta one for a player who did not accept the beta.
      if (!isRustEra(targetVersion)) throw new Error(`La version ${targetVersion} n'a pas le nouveau launcher.`);
      found = pickRelease([ctx.release], targetVersion, platform);
    } else {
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
      found = pickRelease(releases, version, platform);
    }
    if (!found) throw new Error(`Nouveau launcher introuvable dans la version ${targetVersion}.`);
    log(`release ${found.release.tag_name}, asset ${name}`);

    step = 'checksum';
    const checksumText = (async () => (await github(found.checksum.browser_download_url)).text())();
    const expected = parseSha256(await withTimeout(checksumText, GITHUB_TIMEOUT_MS, 'GitHub ne répond pas'), name);

    step = 'download';
    const dir = path.join(userData, MIGRATION_DIR);
    fsImpl.mkdirSync(dir, { recursive: true });
    const binary = path.join(dir, name);
    const info = { version: targetVersion, channel: found.release.prerelease ? 'beta' : 'official', filesChanged: 1, filesTotal: 1, fullInstaller: true };
    if (await cachedBinaryMatches(binary, expected, { sha256File, fsImpl })) {
      log('reusing the binary verified by the compatibility test');
    } else {
      const task = { url: found.binary.browser_download_url, dest: binary, size: found.binary.size, executable: platform !== 'win32' };
      for (let attempt = 1; ; attempt++) {
        await download([task], (state) => send({ ...info, ...state }));
        if ((await sha256File(binary)) === expected) break;
        fsImpl.rmSync(binary, { force: true }); // a leftover of the same size, or a corrupted download
        if (attempt >= 2) throw new Error('Nouveau launcher corrompu (SHA-256 différent), réessaie plus tard.');
      }
      writeSidecar(binary, expected, fsImpl);
    }
    if (platform !== 'win32') fsImpl.chmodSync(binary, 0o755);
    send({ ...info, phase: 'installing' });

    // The binary must really run here before anything is replaced (missing DLL, too old glibc, ...).
    step = 'probe';
    const probed = await probeBinary(binary, targetVersion, { spawnImpl, timeoutMs: ctx.probeTimeoutMs || PROBE_TIMEOUT_MS });
    log(`probe ok: ${probed}`);

    // c. The account (best effort: without it the player just logs in again in the new launcher).
    step = 'account';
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
    step = 'swap';
    const swap =
      platform === 'win32'
        ? swapWindows({ execPath, newBinary: binary, expectedSha256: expected, fsImpl, retry: ctx.retry })
        : swapLinux({ appImage: env.APPIMAGE, newBinary: binary, fsImpl });
    log(`swapped ${swap.target}`);

    // e. Start the Rust launcher. If it can't start, or stops at once with an error, put the Electron launcher back.
    // cwd: the install folder on Windows (what the shortcut uses), the home folder on Linux (never Electron's cwd).
    step = 'start';
    send({ phase: 'restarting', version: targetVersion });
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
          rolledBack = true;
          log('rolled back');
        } catch (rollbackErr) {
          step = 'rollback';
          log(`rollback failed: ${rollbackErr.message}`);
        }
      }
      throw err;
    }
    return { target: swap.target };
  }
}

// ---------------------------------------------------------------------------
// Silent compatibility test (from 1.5.1, before any official 2.0): never replaces anything
// ---------------------------------------------------------------------------

/**
 * Whether this start may run the background compatibility test (local conditions only). Returns { ok, reason }.
 * state = settings.rustProbe ({ checkedAt, target, at, ok, reason }) of the earlier tests.
 */
function shouldProbe({ platform, isPackaged, version, env = {}, settings = {}, now = Date.now(), isOldApp = false }) {
  if (!isPackaged && env.ATM_FORCE_BRIDGE !== '1') return { ok: false, reason: 'dev run (set ATM_FORCE_BRIDGE=1)' };
  if (isRustEra(version)) return { ok: false, reason: 'already a Rust-era version' };
  if (!assetName(platform)) return { ok: false, reason: `no Rust launcher for ${platform}` };
  if (isOldApp) return { ok: false, reason: 'old ModdedQC app' };
  if (settings.stayOnElectron) return { ok: false, reason: 'the player went back to the Electron launcher' };
  const checkedAt = Number(settings.rustProbe?.checkedAt) || 0;
  if (checkedAt && now - checkedAt >= 0 && now - checkedAt < PROBE_CHECK_EVERY_MS) return { ok: false, reason: 'checked recently' };
  return { ok: true, reason: null };
}

/** Whether the build `target` should be tested now: never tested, another build, or tested a day ago or more. */
function probeDue(state, target, now = Date.now()) {
  if (!state || state.target !== target) return true;
  const at = Number(state.at) || 0;
  return !at || now - at < 0 || now - at >= PROBE_EVERY_MS;
}

/**
 * The compatibility test, with everything injected (Electron-free). Reads the release list, takes the newest
 * release >= 2.0.0 with the Rust binary of this OS (pre-releases included), downloads and verifies it into
 * <userData>/rust-migration/ (or reuses the copy already there), runs `--version`, and reports
 * telemetry('probe', { target, ok, reason }). Never replaces, imports or starts anything.
 * ctx = { platform, repo, userData, github, githubApi, sha256File, spawnImpl, fsImpl, fetchImpl, state, now, log,
 *         telemetry, isBusy() }
 * Resolves with the new settings.rustProbe state (always: errors are logged, never thrown).
 */
async function probeCore(ctx) {
  const { platform, repo, userData, github, githubApi, sha256File } = ctx;
  const fsImpl = ctx.fsImpl || fs;
  const log = ctx.log || (() => {});
  const now = ctx.now ?? Date.now();
  const isBusy = ctx.isBusy || (() => false);
  const state = { ...(ctx.state || {}), checkedAt: now };
  try {
    const name = assetName(platform);
    if (!name || !repo) return state;
    const list = (async () => (await github(`${githubApi}/repos/${repo}/releases?per_page=30`)).json())();
    // Pre-releases included on purpose (owner's spec: measure compatibility before the official 2.0). Accepted
    // risk: the binary is only checked against the .sha256 of the same release, which is the same trust as the
    // Electron file update itself (app-update.json from the same releases); it is only run with `--version`,
    // inside <userData>/rust-migration, and is never swapped in for an official player (pickMigrationTarget /
    // handoffTarget only migrate official players to an official release).
    const found = pickMigrationTarget(await withTimeout(list, GITHUB_TIMEOUT_MS, 'GitHub ne répond pas'), { platform, beta: true });
    if (!found) {
      log('probe: no Rust release yet');
      return state;
    }
    if (!probeDue(ctx.state, found.version, now)) return state;
    const checksumText = (async () => (await github(found.checksum.browser_download_url)).text())();
    const expected = parseSha256(await withTimeout(checksumText, GITHUB_TIMEOUT_MS, 'GitHub ne répond pas'), name);

    const dir = path.join(userData, MIGRATION_DIR);
    fsImpl.mkdirSync(dir, { recursive: true });
    const binary = path.join(dir, name);
    if (await cachedBinaryMatches(binary, expected, { sha256File, fsImpl })) {
      log(`probe: reusing ${found.version}`);
    } else {
      if (isBusy()) return { ...ctx.state, checkedAt: ctx.state?.checkedAt }; // a game is being installed: next start
      await (ctx.downloadVerified || downloadVerified)({
        url: found.binary.browser_download_url,
        dest: binary,
        expected,
        maxBytes: found.binary.size ? found.binary.size + 1024 * 1024 : 0,
        executable: platform !== 'win32',
        fetchImpl: ctx.fetchImpl || fetch,
        stallMs: ctx.stallMs,
        maxMs: ctx.maxMs,
      });
      writeSidecar(binary, expected, fsImpl);
      log(`probe: downloaded ${found.version}`);
    }
    if (platform !== 'win32') fsImpl.chmodSync(binary, 0o755);

    let ok = true;
    let reason = null;
    try {
      await probeBinary(binary, found.version, { spawnImpl: ctx.spawnImpl || spawn, timeoutMs: ctx.probeTimeoutMs || PROBE_TIMEOUT_MS });
    } catch (err) {
      ok = false;
      reason = shortReason(err);
    }
    log(`probe ${found.version}: ${ok ? 'ok' : `failed (${reason})`}`);
    try {
      ctx.telemetry?.('probe', reason ? { target: found.version, ok, reason } : { target: found.version, ok });
    } catch {
      // never a reason to fail
    }
    return { ...state, target: found.version, at: now, ok, reason };
  } catch (err) {
    // Network, GitHub, download: given up silently (not a compatibility result), tried again later.
    log(`probe abandoned: ${err.message}`);
    return state;
  }
}

// ---------------------------------------------------------------------------
// Electron side (called from main.js)
// ---------------------------------------------------------------------------

/**
 * Runs the migration if this start should. Returns true when the Rust launcher took over (the app is quitting),
 * false to go on with the normal Electron launcher.
 * deps = { version, repo, loadSettings(), saveSettings(partial), createWindow() -> BrowserWindow (updater.html),
 *          release?, window?, telemetry? }
 * release: the release chosen by handoffTarget (one-open migration from < 2.0.0); window: an update window already
 * loaded (the startup update's), used instead of createWindow() and closed at the end like it; telemetry:
 * { track(event, data), flush(ms) } (telemetry.js).
 */
async function maybeMigrate({ version, repo, loadSettings, saveSettings, createWindow, release = null, window: given = null, telemetry = null }) {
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
    target: release ? updater.versionOf(release) : null,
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
  log(`start: version ${version}${release ? ` -> ${release.tag_name}` : ''}, ${process.platform}, ${process.execPath}`);

  let win = given && !given.isDestroyed() ? given : null;
  try {
    if (!win) win = createWindow();
    else win.show();
    if (win !== given) await withTimeout(new Promise((resolve) => win.webContents.once('did-finish-load', resolve)), 10_000, 'window').catch(() => {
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
      release,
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
      telemetry: telemetry ? (event, data) => telemetry.track(event, data) : null,
    });
    log('done, quitting Electron');
    try {
      saveSettings({ rustMigrationFailedAt: null, rustMigrationBlocked: null, rustMigratedAt: Date.now() });
    } catch {
      // not needed by the Rust launcher
    }
    // The migration report is sent before quitting (at most 3 s, never blocking for longer).
    await Promise.all([new Promise((resolve) => setTimeout(resolve, 500)), telemetry ? telemetry.flush(3000) : null]);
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

/**
 * Background compatibility test (from 1.5.1): called once the launcher window is shown, never blocks anything.
 * deps = { version, repo, loadSettings(), saveSettings(partial), isBusy(), telemetry }
 */
async function maybeProbe({ version, repo, loadSettings, saveSettings, isBusy = () => false, telemetry = null }) {
  try {
    const { app } = require('electron');
    const legacy = require('./legacy');
    const updater = require('./updater');
    const { sha256File } = require('./download');
    const settings = loadSettings();
    const check = shouldProbe({ platform: process.platform, isPackaged: app.isPackaged, version, env: process.env, settings, isOldApp: legacy.isOldApp() });
    if (!check.ok || isBusy()) return;
    const userData = app.getPath('userData');
    const dir = path.join(userData, MIGRATION_DIR);
    const releaseLock = acquireLock(dir);
    if (!releaseLock) return; // a migration (or another test) is running
    try {
      const logFile = path.join(dir, 'bridge.log');
      const state = await probeCore({
        platform: process.platform,
        repo,
        userData,
        github: updater.github,
        githubApi: updater.GITHUB_API,
        sha256File,
        state: settings.rustProbe || null,
        isBusy,
        telemetry: telemetry ? (event, data) => telemetry.track(event, data) : null,
        log: (msg) => {
          try {
            fs.appendFileSync(logFile, `${new Date().toISOString()} ${msg}\n`);
          } catch {
            // never a reason to fail
          }
        },
      });
      saveSettings({ rustProbe: state });
    } finally {
      releaseLock();
    }
  } catch (err) {
    console.warn(`Test du nouveau launcher impossible: ${err.message}`);
  }
}

module.exports = {
  assetName,
  isRustEra,
  candidateTags,
  pickRelease,
  rustAssets,
  pickMigrationTarget,
  handoffTarget,
  parseSha256,
  shouldMigrate,
  shouldProbe,
  probeDue,
  probeCore,
  maybeProbe,
  downloadVerified,
  cachedBinaryMatches,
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
  PROBE_EVERY_MS,
  PROBE_CHECK_EVERY_MS,
};
