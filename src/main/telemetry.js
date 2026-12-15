// Anonymous launcher telemetry for the admin website ("Launcher" tab): starts, compatibility tests of the Rust
// launcher, migrations, game launches and errors. POST <serverUrl>/api/launcher/telemetry, one small JSON event.
//
// - installId: a random UUID made once and kept in settings.json ("telemetryId"); the Rust launcher reads the same
//   key in the same file, so a migrated install keeps its id. Nothing else identifies the PC (no IP, no path).
// - player: the Minecraft name when signed in (the website already shows it in its "Joueurs" tab).
// - Fire-and-forget: 5 s timeout, never blocks or throws, at most one queued retry, nothing sent when the
//   website's address is unknown.
// The pure parts (payload building and validation, mirrored on the website) are tested by tools/test-bridge.js.
const crypto = require('crypto');
const os = require('os');

const ENDPOINT = 'api/launcher/telemetry';
const TIMEOUT_MS = 5000;
const MAX_BODY = 4096;
const RETRY_DELAY_MS = 60_000;

const UUID_V4 = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
const PLAYER = /^[A-Za-z0-9_]{1,16}$/;
const VERSION = /^\d+\.\d+\.\d+(-dev)?$/;
const OS_NAMES = { win32: 'windows', linux: 'linux', darwin: 'macos' };

// Per event: field -> rule. Strings: { type: 'string', max, required }; ints: { type: 'int', min, max }.
const EVENTS = {
  start: { startupMs: { type: 'int', min: 0, max: 600_000 } },
  probe: {
    target: { type: 'version', required: true },
    ok: { type: 'bool', required: true },
    reason: { type: 'string', max: 120 },
  },
  migration: {
    target: { type: 'version', required: true },
    outcome: { type: 'enum', values: ['success', 'failed', 'rolled_back'], required: true },
    step: { type: 'string', max: 40 },
    reason: { type: 'string', max: 120 },
  },
  launch: { prepMs: { type: 'int', min: 0, max: 3_600_000 }, solo: { type: 'bool' } },
  error: { code: { type: 'string', max: 40, required: true, pattern: /[^A-Za-z0-9_.:-]/g }, message: { type: 'string', max: 200 } },
};

const isObject = (v) => v !== null && typeof v === 'object' && !Array.isArray(v);
const isInt = (v) => typeof v === 'number' && Number.isInteger(v);

/** Removes the home folder from a text (paths in error messages would show the Windows user name). */
function scrub(text, home = os.homedir()) {
  let out = String(text ?? '');
  if (home && home.length > 2) out = out.split(home).join('~');
  return out.replace(/\s+/g, ' ').trim();
}

/** Cleans `data` for `event`: unknown keys dropped, strings scrubbed, trimmed and cut, numbers rounded and clamped. */
function sanitizeData(event, data = {}) {
  const rules = EVENTS[event];
  const out = {};
  if (!rules || !isObject(data)) return out;
  for (const [key, rule] of Object.entries(rules)) {
    const value = data[key];
    if (value === undefined || value === null) continue;
    if (rule.type === 'string') {
      let text = scrub(value);
      if (rule.pattern) text = text.replace(rule.pattern, ''); // error codes: the site accepts [A-Za-z0-9_.:-] only
      text = text.slice(0, rule.max).trim();
      if (text) out[key] = text;
    } else if (rule.type === 'int') {
      const n = Math.round(Number(value));
      if (Number.isFinite(n)) out[key] = Math.min(rule.max, Math.max(rule.min, n));
    } else if (rule.type === 'bool') {
      out[key] = Boolean(value);
    } else if (rule.type === 'version') {
      const v = String(value).replace(/^v/, '');
      if (VERSION.test(v)) out[key] = v;
    } else if (rule.type === 'enum') {
      if (rule.values.includes(value)) out[key] = value;
    }
  }
  return out;
}

/**
 * Strict check of a payload, exactly like the website's: returns { ok: true } or { ok: false, error }.
 * Unknown keys (top level or in data) and over-long strings are refused, not cut.
 */
function validatePayload(body) {
  const fail = (error) => ({ ok: false, error });
  if (!isObject(body)) return fail('body');
  const allowed = new Set(['installId', 'player', 'launcher', 'version', 'channel', 'os', 'osVersion', 'arch', 'event', 'data']);
  for (const key of Object.keys(body)) if (!allowed.has(key)) return fail(`unknown key ${key}`);
  if (typeof body.installId !== 'string' || !UUID_V4.test(body.installId)) return fail('installId');
  if (body.player !== undefined && (typeof body.player !== 'string' || !PLAYER.test(body.player))) return fail('player');
  if (!['electron', 'rust'].includes(body.launcher)) return fail('launcher');
  if (typeof body.version !== 'string' || !VERSION.test(body.version)) return fail('version');
  if (!['official', 'beta'].includes(body.channel)) return fail('channel');
  if (!['windows', 'linux', 'macos'].includes(body.os)) return fail('os');
  if (typeof body.osVersion !== 'string' || body.osVersion.length > 64) return fail('osVersion');
  if (typeof body.arch !== 'string' || body.arch.length > 16) return fail('arch');
  const rules = EVENTS[body.event];
  if (typeof body.event !== 'string' || !rules) return fail('event');
  const data = body.data === undefined ? {} : body.data;
  if (!isObject(data)) return fail('data');
  for (const key of Object.keys(data)) if (!rules[key]) return fail(`unknown data key ${key}`);
  for (const [key, rule] of Object.entries(rules)) {
    const value = data[key];
    if (value === undefined) {
      if (rule.required) return fail(`missing ${key}`);
      continue;
    }
    const bad =
      (rule.type === 'string' && (typeof value !== 'string' || value.length > rule.max || (rule.pattern && (!value || new RegExp(rule.pattern.source).test(value))))) ||
      (rule.type === 'int' && (!isInt(value) || value < rule.min || value > rule.max)) ||
      (rule.type === 'bool' && typeof value !== 'boolean') ||
      (rule.type === 'version' && (typeof value !== 'string' || !VERSION.test(value))) ||
      (rule.type === 'enum' && !rule.values.includes(value));
    if (bad) return fail(`data.${key}`);
  }
  if (Buffer.byteLength(JSON.stringify(body)) > MAX_BODY) return fail('too big');
  return { ok: true };
}

/**
 * "official" or "beta": beta when the build is a pre-release ("1.3.2-dev") or the player turned the beta on.
 * Same rule as the Rust launcher (launcher-rs/src/telemetry.rs).
 */
const channelOf = (version, betaEnabled = false) =>
  String(version).includes('-') || betaEnabled === true ? 'beta' : 'official';

/**
 * Builds one event. base = { installId, player?, launcher, version, platform?, osVersion?, arch? }.
 * Returns the payload, or null when it would not pass validatePayload (it is then not sent).
 */
function buildPayload(base, event, data) {
  const player = base.player && PLAYER.test(base.player) ? base.player : undefined;
  const payload = {
    installId: String(base.installId || ''),
    ...(player ? { player } : {}),
    launcher: base.launcher || 'electron',
    version: String(base.version || '').replace(/^v/, ''),
    channel: channelOf(base.version, base.beta),
    os: OS_NAMES[base.platform || process.platform] || '',
    osVersion: String(base.osVersion ?? os.release()).trim().slice(0, 64),
    arch: String(base.arch ?? process.arch).trim().slice(0, 16),
    event,
    data: sanitizeData(event, data),
  };
  return validatePayload(payload).ok ? payload : null;
}

/** The id kept in settings.json ("telemetryId"), made once with crypto.randomUUID(). */
function ensureInstallId(settings, save) {
  const saved = settings?.telemetryId;
  if (typeof saved === 'string' && UUID_V4.test(saved)) return saved.toLowerCase();
  const id = crypto.randomUUID();
  try {
    save({ telemetryId: id });
  } catch {
    // not saved: a new id at the next start, nothing worse
  }
  return id;
}

/**
 * Where events go, or null when the website's address is unknown (missing, not http(s), or the placeholder
 * "ton-site-admin" of the committed launcher.config.json, replaced by the real address when building releases).
 */
function endpointOf(serverUrl) {
  try {
    if (!serverUrl) return null;
    const url = new URL(ENDPOINT, serverUrl);
    if (!['https:', 'http:'].includes(url.protocol) || /(^|\.)ton-site-admin\./.test(url.hostname)) return null;
    return url.toString();
  } catch {
    return null;
  }
}

/**
 * Short error code for an installation/launch error: "<context>_<kind>" (e.g. "install_ENOSPC", "play_network").
 * Returns null for what is not a launcher error (cancelled by the player, maintenance, ...: err.expected).
 */
function errorCode(context, err) {
  if (!err || err.cancelled || err.expected) return null;
  const message = String(err.message || err);
  let kind;
  if (typeof err.code === 'string' && /^[A-Z0-9_]{2,24}$/.test(err.code)) kind = err.code;
  else if (/HTTP \d|fetch failed|ECONN|ETIMEDOUT|ENOTFOUND|EAI_AGAIN|injoignable|timeout|ne répond pas/i.test(message)) kind = 'network';
  else if (/SHA|corromp/i.test(message)) kind = 'corrupt';
  else if (/java/i.test(message)) kind = 'java';
  else if (/compte|account|microsoft|xbox|token|connexion/i.test(message)) kind = 'auth';
  else if (/neoforge/i.test(message)) kind = 'neoforge';
  else kind = 'failed';
  return `${context}_${kind}`.replace(/[^A-Za-z0-9_.-]/g, '').slice(0, 40);
}

// ---------------------------------------------------------------------------
// Sending (Electron main process; plain fetch, so it also works in tests)
// ---------------------------------------------------------------------------

let config = null; // { endpoint, base: { installId, launcher, version }, getPlayer, fetchImpl }
const inFlight = new Set();
let queued = null; // the one event waiting for its retry
let retryTimer = null;

/**
 * deps = { serverUrl, version, loadSettings(), saveSettings(partial), getPlayer() -> name|null, fetchImpl? }
 * Nothing is sent before this, nor when the website's address is unknown.
 */
function configure({ serverUrl, version, loadSettings, saveSettings, getPlayer = () => null, fetchImpl = null }) {
  const isBeta = () => {
    try {
      return loadSettings()?.beta?.enabled === true;
    } catch {
      return false;
    }
  };
  try {
    const endpoint = endpointOf(serverUrl);
    if (!endpoint) {
      config = null;
      return;
    }
    const installId = ensureInstallId(loadSettings(), saveSettings);
    config = { endpoint, base: { installId, launcher: 'electron', version }, getPlayer, isBeta, fetchImpl };
  } catch {
    config = null;
  }
}

/** One POST. Resolves 'ok', 'drop' (refused: never retried) or 'retry' (network, website asleep, rate limited). */
async function postOnce(payload) {
  try {
    const doFetch = config?.fetchImpl || fetch;
    const res = await doFetch(config.endpoint, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    if (res.ok) return 'ok';
    return res.status === 429 || res.status >= 500 ? 'retry' : 'drop';
  } catch {
    return 'retry';
  }
}

function scheduleRetry(payload) {
  queued = payload; // only the latest failed event is kept: never a pile of retries
  if (retryTimer) return;
  retryTimer = setTimeout(() => {
    retryTimer = null;
    const next = queued;
    queued = null;
    if (next && config) remember(postOnce(next)); // last try: dropped if it fails again
  }, RETRY_DELAY_MS);
  retryTimer.unref?.();
}

function remember(promise) {
  const p = promise.catch(() => {}).finally(() => inFlight.delete(p));
  inFlight.add(p);
  return p;
}

/** Sends one event in the background. The promise resolves when it is done; it never rejects. */
function track(event, data = {}) {
  try {
    if (!config) return Promise.resolve();
    let player = null;
    try {
      player = config.getPlayer?.() || null;
    } catch {
      // not signed in
    }
    const payload = buildPayload({ ...config.base, player, beta: config.isBeta?.() === true }, event, data);
    if (!payload) return Promise.resolve();
    return remember(
      postOnce(payload).then((result) => {
        if (result === 'retry') scheduleRetry(payload);
      }),
    );
  } catch {
    return Promise.resolve();
  }
}

/** Waits for the events being sent, at most `ms` (before quitting). Never rejects. */
function flush(ms = 3000) {
  let timer;
  return Promise.race([Promise.all([...inFlight]), new Promise((resolve) => (timer = setTimeout(resolve, ms)))]).finally(() => clearTimeout(timer));
}

/** Tests only: forgets the configuration and the queued retry. */
function reset() {
  config = null;
  queued = null;
  if (retryTimer) clearTimeout(retryTimer);
  retryTimer = null;
}

module.exports = {
  configure,
  track,
  flush,
  reset,
  buildPayload,
  validatePayload,
  sanitizeData,
  ensureInstallId,
  endpointOf,
  errorCode,
  scrub,
  channelOf,
  EVENTS,
  MAX_BODY,
};
