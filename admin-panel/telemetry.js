// Anonymous launcher telemetry for the "Launcher" tab: the Electron (1.5.1+) and Rust (2.x) launchers send small
// events (start, compatibility probe, migration, game launch, error) to POST /api/launcher/telemetry, and the admin
// website shows them through GET /api/launcher/stats.
//
// - Public endpoint (the launchers have no admin login): strict schema, JSON only, 4 KB max (checked while reading),
//   60 requests per minute per IP. The IP is only used for that limit, in memory, as a salted hash: never stored,
//   never logged.
// - Aggregated: counters per day + the latest state of each install (installId = random UUID made by the launcher).
//   Kept 90 days, at most MAX_INSTALLS installs (the ones not seen for the longest time are dropped first).
// - Saved encrypted like the players list and the stats (the admin-data branch is in a public repository, and the
//   installs list contains Minecraft names): written to disk at most once per FLUSH_DELAY, committed to GitHub at
//   most once per GITHUB_DELAY (like stats.js), so a burst of events never spams the admin-data branch.
// - Abuse bounds: a sender can't create many installs (NEW_INSTALLS_PER_IP per day per IP, NEW_INSTALLS_PER_DAY in
//   all), so the install table (MAX_INSTALLS, sized for this community) can't be filled or replaced by a flood.
const crypto = require('crypto');
const fs = require('fs');
const path = require('path');

const FILE = 'telemetry.enc';
const MAX_BODY = 4096;
const RATE_LIMIT = 60; // requests per minute per IP
const RATE_WINDOW = 60_000;
const MAX_RATE_ENTRIES = 50_000; // IPs tracked at the same time (memory bound; the oldest are dropped first)
const FLUSH_DELAY = 60_000; // at most one disk write per minute
const GITHUB_DELAY = 10 * 60_000; // at most one GitHub commit per 10 minutes
const NEW_INSTALLS_PER_IP = 10; // new installIds accepted per IP per day (a household, a shared connection)
const NEW_INSTALLS_PER_DAY = 500; // new installIds accepted per day in all (release day included)
const KEEP_DAYS = 90;
const STATS_DAYS = 30;
const MAX_INSTALLS = 2_000;
const MAX_ERROR_CODES_PER_DAY = 100;
const MAX_ERROR_META = 500;
const MAX_LIST = 300; // installs in /api/launcher/stats
const MAX_REASON_PLAYERS = 50;
const DAY = 86_400_000;

// Upper bounds (ms) of the duration histogram buckets used for the P90 (bounded memory, mergeable per day).
const BUCKETS = [
  250, 500, 750, 1000, 1500, 2000, 3000, 4000, 5000, 7500, 10_000, 15_000, 20_000, 30_000, 45_000, 60_000, 90_000,
  120_000, 180_000, 240_000, 300_000, 450_000, 600_000, 900_000, 1_200_000, 1_800_000, 2_700_000, 3_600_000,
];

// ---------------------------------------------------------------------------
// Validation (the CONTRACT shared with the Electron and Rust launchers)
// ---------------------------------------------------------------------------

const UUID_V4 = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
const PLAYER = /^[A-Za-z0-9_]{1,16}$/;
const VERSION = /^\d{1,6}\.\d{1,6}\.\d{1,6}(-dev)?$/;
const TOP_KEYS = new Set(['installId', 'player', 'launcher', 'version', 'channel', 'os', 'osVersion', 'arch', 'event', 'data']);

function invalid(message) {
  return Object.assign(new Error(message), { status: 400 });
}

// Error codes come from the public endpoint: they are keys of prototype-free objects ("__proto__", "constructor"...
// are then plain keys, never Object.prototype members).
const dict = (from) => Object.assign(Object.create(null), from && typeof from === 'object' ? from : {});
const isObject = (value) => value !== null && typeof value === 'object' && !Array.isArray(value);
// Control characters removed, invisible/bidi formatting characters (zero-width, LRM/RLM, embeddings and overrides,
// isolates, BOM, soft hyphen) dropped so a value can't pretend to be another one in the admin UI, then trimmed.
const cleanText = (value) =>
  value
    .replace(/[\u0000-\u001f\u007f-\u009f]/g, ' ')
    .replace(/[\u00ad\u061c\u180e\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff\ufff9-\ufffb]/g, '')
    .trim();
const ERROR_CODE = /^[A-Za-z0-9_.:-]{1,40}$/;

// Field rules: each returns the cleaned value or throws. `optional` fields may be missing or null.
const rules = {
  text: (max, { truncate = false } = {}) => (value, name) => {
    if (typeof value !== 'string') throw invalid(`${name} : texte attendu`);
    const text = cleanText(value);
    if (text.length > max) {
      if (!truncate) throw invalid(`${name} : ${max} caractères maximum`);
      return text.slice(0, max);
    }
    return text;
  },
  version: () => (value, name) => {
    if (typeof value !== 'string' || !VERSION.test(value)) throw invalid(`${name} : version invalide`);
    return value;
  },
  bool: () => (value, name) => {
    if (typeof value !== 'boolean') throw invalid(`${name} : vrai/faux attendu`);
    return value;
  },
  int: (min, max) => (value, name) => {
    if (!Number.isInteger(value) || value < min || value > max) throw invalid(`${name} : entier de ${min} à ${max} attendu`);
    return value;
  },
  oneOf: (...values) => (value, name) => {
    if (!values.includes(value)) throw invalid(`${name} : valeur inconnue`);
    return value;
  },
};

// Per event: { field: [rule, required] }. Free text (reason, message) is cut to its limit instead of refusing the
// whole event, so an error report is never lost because its message is long; identifiers are refused when too long.
const DATA_SCHEMA = {
  start: { startupMs: [rules.int(0, 600_000), false] },
  probe: {
    target: [rules.version(), true],
    ok: [rules.bool(), true],
    reason: [rules.text(120, { truncate: true }), false],
  },
  migration: {
    target: [rules.version(), true],
    outcome: [rules.oneOf('success', 'failed', 'rolled_back'), true],
    step: [rules.text(40), false],
    reason: [rules.text(120, { truncate: true }), false],
  },
  launch: { prepMs: [rules.int(0, 3_600_000), false], solo: [rules.bool(), false] },
  error: {
    code: [(value, name) => {
      const code = rules.text(40)(value, name);
      if (!ERROR_CODE.test(code)) throw invalid(`${name} : lettres, chiffres et _ . : - seulement`);
      return code;
    }, true],
    message: [rules.text(200, { truncate: true }), false],
  },
};

/** Checks a telemetry body. Returns the cleaned event, or throws an error with status 400. */
function validate(body) {
  if (!isObject(body)) throw invalid('Objet JSON attendu');
  for (const key of Object.keys(body)) if (!TOP_KEYS.has(key)) throw invalid(`Champ inconnu : ${key}`);

  if (typeof body.installId !== 'string' || !UUID_V4.test(body.installId)) throw invalid('installId : UUID v4 attendu');
  let player = null;
  if (body.player !== undefined && body.player !== null) {
    if (typeof body.player !== 'string' || !PLAYER.test(body.player)) throw invalid('player : nom Minecraft invalide');
    player = body.player;
  }
  const event = {
    installId: body.installId.toLowerCase(),
    player,
    launcher: rules.oneOf('electron', 'rust')(body.launcher, 'launcher'),
    version: rules.version()(body.version, 'version'),
    channel: rules.oneOf('official', 'beta')(body.channel, 'channel'),
    os: rules.oneOf('windows', 'linux', 'macos')(body.os, 'os'),
    osVersion: rules.text(64)(body.osVersion, 'osVersion'),
    arch: rules.text(16)(body.arch, 'arch'),
    event: rules.oneOf(...Object.keys(DATA_SCHEMA))(body.event, 'event'),
    data: {},
  };

  const schema = DATA_SCHEMA[event.event];
  const data = body.data === undefined || body.data === null ? {} : body.data;
  if (!isObject(data)) throw invalid('data : objet attendu');
  for (const key of Object.keys(data)) if (!Object.hasOwn(schema, key)) throw invalid(`data.${key} : champ inconnu`);
  for (const [key, [rule, required]] of Object.entries(schema)) {
    const value = data[key];
    if (value === undefined || value === null) {
      if (required) throw invalid(`data.${key} : requis`);
      continue;
    }
    event.data[key] = rule(value, `data.${key}`);
  }
  return event;
}

// ---------------------------------------------------------------------------
// Rate limit (in memory; IPs are only kept as salted hashes for one minute)
// ---------------------------------------------------------------------------

const rateSalt = crypto.randomBytes(16);
let rates = new Map(); // hash(ip) -> { count, until }
let newInstalls = new Map(); // hash(ip) -> { count, until }: new installIds per IP per day
let newToday = { day: null, count: 0 }; // new installIds today, all IPs together
let now = () => Date.now();

const ipHash = (ip) => crypto.createHash('sha256').update(rateSalt).update(String(ip || '')).digest('base64');

/**
 * Counts one hit for `id` in `map` (fixed window), returns the new count. Bounded memory: when the map is full,
 * expired entries go first, then the oldest ones (a flood from many IPs then only pushes out other flood entries,
 * it never makes the limit refuse every new IP).
 */
function hit(map, id, windowMs, t) {
  let entry = map.get(id);
  if (!entry || entry.until <= t) {
    map.delete(id);
    if (map.size >= MAX_RATE_ENTRIES) {
      for (const [k, value] of map) if (value.until <= t) map.delete(k);
      for (const k of map.keys()) {
        if (map.size < MAX_RATE_ENTRIES) break;
        map.delete(k);
      }
    }
    entry = { count: 0, until: t + windowMs };
    map.set(id, entry);
  }
  entry.count += 1;
  return entry.count;
}

/** True when this IP may send one more event now (counts it). */
function allow(ip) {
  return hit(rates, ipHash(ip), RATE_WINDOW, now()) <= RATE_LIMIT;
}

/** True when this IP may add one more install today (counts it), within the daily total too. */
function allowNewInstall(ip) {
  const t = now();
  const today = dayKey(t);
  if (newToday.day !== today) newToday = { day: today, count: 0 };
  if (newToday.count >= NEW_INSTALLS_PER_DAY) return false;
  if (hit(newInstalls, ipHash(ip), DAY, t) > NEW_INSTALLS_PER_IP) return false;
  newToday.count += 1;
  return true;
}

// Expired entries are also removed regularly, so the maps never keep an IP longer than needed.
setInterval(() => {
  const t = now();
  for (const map of [rates, newInstalls]) for (const [k, value] of map) if (value.until <= t) map.delete(k);
}, RATE_WINDOW).unref();

// ---------------------------------------------------------------------------
// Aggregated data
// ---------------------------------------------------------------------------

let data = empty();
let file = null;
let key = null;
let persist = null;
let timer = null;
let dirty = false;
let githubTimer = null;
let githubDirty = false;


function empty() {
  return { since: new Date(now()).toISOString(), days: {}, installs: {}, errors: dict() };
}

// The installs, in least-recently-seen-first order (a Map keeps insertion order: an update moves to the end).
let installs = new Map();

const dayKey = (time) => new Date(time).toISOString().slice(0, 10);

function emptyDay() {
  return {
    starts: 0, launches: 0, errors: 0, probes: 0, migrations: 0, active: 0,
    errorCodes: dict(),
    startup: { sum: 0, count: 0, hist: [] },
    prep: { sum: 0, count: 0, hist: [] },
  };
}

function addDuration(slot, ms) {
  slot.sum += ms;
  slot.count += 1;
  let index = BUCKETS.findIndex((limit) => ms <= limit);
  if (index < 0) index = BUCKETS.length - 1;
  while (slot.hist.length <= index) slot.hist.push(0);
  slot.hist[index] += 1;
}

/** Adds one validated event to the counters and to its install's latest state. */
function record(event) {
  const t = now();
  const at = new Date(t).toISOString();
  const today = dayKey(t);
  const day = (data.days[today] ||= emptyDay());

  const previous = installs.get(event.installId);
  const install = previous || { firstSeen: at, lastDay: null, wasElectron: false, probe: null, migration: null, player: null };
  installs.delete(event.installId); // re-inserted at the end: most recently seen
  install.player = event.player || install.player; // a signed-out launcher keeps the last known name
  Object.assign(install, {
    launcher: event.launcher,
    version: event.version,
    channel: event.channel,
    os: event.os,
    osVersion: event.osVersion,
    arch: event.arch,
    lastSeen: at,
  });
  if (event.launcher === 'electron') install.wasElectron = true;
  if (install.lastDay !== today) {
    install.lastDay = today;
    day.active += 1;
  }
  installs.set(event.installId, install);
  while (installs.size > MAX_INSTALLS) installs.delete(installs.keys().next().value);

  const d = event.data;
  switch (event.event) {
    case 'start':
      day.starts += 1;
      if (d.startupMs !== undefined) addDuration(day.startup, d.startupMs);
      break;
    case 'launch':
      day.launches += 1;
      if (d.prepMs !== undefined) addDuration(day.prep, d.prepMs);
      break;
    case 'probe':
      day.probes += 1;
      install.probe = { ok: d.ok, reason: d.reason || null, target: d.target, at };
      break;
    case 'migration':
      day.migrations += 1;
      install.migration = { outcome: d.outcome, step: d.step || null, reason: d.reason || null, target: d.target, at };
      // Every migration starts from Electron: a failed/rolled back one is reported by Electron, a successful one by
      // the Rust launcher right after the swap (its first event can be this one: 2.0.0-dev testers had no telemetry).
      install.wasElectron = true;
      break;
    case 'error': {
      day.errors += 1;
      if (Object.hasOwn(day.errorCodes, d.code) || Object.keys(day.errorCodes).length < MAX_ERROR_CODES_PER_DAY) {
        day.errorCodes[d.code] = (day.errorCodes[d.code] || 0) + 1;
      }
      delete data.errors[d.code];
      data.errors[d.code] = { lastMessage: d.message || null, lastAt: at };
      const codes = Object.keys(data.errors);
      for (let i = 0; i < codes.length - MAX_ERROR_META; i += 1) delete data.errors[codes[i]];
      break;
    }
    default:
      break;
  }
  changed();
}

/** Drops the days and installs older than KEEP_DAYS. */
function purge() {
  const t = now();
  const oldestDay = dayKey(t - (KEEP_DAYS - 1) * DAY);
  for (const day of Object.keys(data.days)) if (day < oldestDay) delete data.days[day];
  const limit = t - KEEP_DAYS * DAY;
  for (const [id, install] of installs) {
    if (Date.parse(install.lastSeen) < limit) installs.delete(id);
  }
  for (const [code, meta] of Object.entries(data.errors)) if (Date.parse(meta.lastAt) < limit) delete data.errors[code];
}

// ---------------------------------------------------------------------------
// Stats for the admin website (GET /api/launcher/stats)
// ---------------------------------------------------------------------------

function percentile(hist, total, p) {
  if (!total) return null;
  const rank = Math.ceil(total * p);
  let seen = 0;
  for (let i = 0; i < hist.length; i += 1) {
    const count = hist[i] || 0;
    if (seen + count >= rank) {
      const low = i === 0 ? 0 : BUCKETS[i - 1];
      const high = BUCKETS[i];
      return Math.round(low + ((high - low) * (rank - seen)) / count);
    }
    seen += count;
  }
  return BUCKETS[BUCKETS.length - 1];
}

const byCount = (a, b) => b.value.count - a.value.count || (a.key < b.key ? -1 : a.key > b.key ? 1 : 0);

function countBy(items, keyOf, fields) {
  const groups = new Map();
  for (const item of items) {
    const k = keyOf(item);
    const group = groups.get(k) || { key: k, value: { ...fields(item), count: 0 } };
    group.value.count += 1;
    groups.set(k, group);
  }
  // Most frequent first; ties in a stable (alphabetical) order
  return [...groups.values()].sort(byCount).map((group) => group.value);
}

function stats() {
  const t = now();
  const seenWithin = (install, days) => t - Date.parse(install.lastSeen) <= days * DAY;
  const all = [...installs.entries()].map(([id, install]) => ({ id, ...install }));
  const recent = all.filter((install) => seenWithin(install, STATS_DAYS));

  // 30 days, oldest first, zero-filled
  const dayKeys = [];
  for (let i = STATS_DAYS - 1; i >= 0; i -= 1) dayKeys.push(dayKey(t - i * DAY));
  const days = dayKeys.map((date) => [date, data.days[date] || emptyDay()]);
  const daily = days.map(([date, d]) => ({
    date, starts: d.starts, launches: d.launches, errors: d.errors, probes: d.probes, migrations: d.migrations, active: d.active,
  }));

  // Durations over the same 30 days
  const merge = (name) => {
    const slot = { sum: 0, count: 0, hist: [] };
    for (const [, d] of days) {
      slot.sum += d[name].sum;
      slot.count += d[name].count;
      d[name].hist.forEach((count, i) => { slot.hist[i] = (slot.hist[i] || 0) + count; });
    }
    return slot;
  };
  const startup = merge('startup');
  const prep = merge('prep');

  // Errors: top 20 codes over 30 days
  const errorCounts = dict();
  for (const [, d] of days) for (const [code, count] of Object.entries(d.errorCodes)) errorCounts[code] = (errorCounts[code] || 0) + count;
  const errors = Object.entries(errorCounts)
    .sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1))
    .slice(0, 20)
    .map(([code, count]) => ({ code, count, lastMessage: data.errors[code]?.lastMessage ?? null, lastAt: data.errors[code]?.lastAt ?? null }));

  // Compatibility probe: latest result per install
  const probed = recent.filter((install) => install.probe);
  const reasons = new Map();
  for (const install of probed) {
    if (install.probe.ok) continue;
    const reason = install.probe.reason || 'raison inconnue';
    const entry = reasons.get(reason) || { reason, count: 0, players: [] };
    entry.count += 1;
    if (install.player && !entry.players.includes(install.player) && entry.players.length < MAX_REASON_PLAYERS) entry.players.push(install.player);
    reasons.set(reason, entry);
  }

  // Migration funnel: Electron installs (including the ones already migrated) -> probe OK -> migrated
  const eligible = recent.filter((install) => install.wasElectron || install.launcher === 'electron');
  const migrated = (install) => install.migration?.outcome === 'success' || (install.wasElectron && install.launcher === 'rust');
  const migrationReasons = countBy(
    eligible.filter((install) => install.migration && install.migration.outcome !== 'success' && !migrated(install)),
    (install) => install.migration.reason || install.migration.step || 'raison inconnue',
    (install) => ({ reason: install.migration.reason || install.migration.step || 'raison inconnue' }),
  );

  return {
    generatedAt: new Date(t).toISOString(),
    active: {
      d1: all.filter((install) => seenWithin(install, 1)).length,
      d7: all.filter((install) => seenWithin(install, 7)).length,
      d30: recent.length,
    },
    versions: countBy(
      recent,
      (install) => `${install.launcher}|${install.version}|${install.channel}`,
      (install) => ({ launcher: install.launcher, version: install.version, channel: install.channel }),
    ),
    os: countBy(recent, (install) => `${install.os}|${install.arch}`, (install) => ({ os: install.os, arch: install.arch })),
    probe: {
      ok: probed.filter((install) => install.probe.ok).length,
      fail: probed.filter((install) => !install.probe.ok).length,
      reasons: [...reasons.values()].map((value) => ({ key: value.reason, value })).sort(byCount).map((group) => group.value),
    },
    migration: {
      electron: eligible.length,
      probedOk: eligible.filter((install) => install.probe?.ok || migrated(install)).length,
      migrated: eligible.filter(migrated).length,
      rolledBack: eligible.filter((install) => !migrated(install) && install.migration?.outcome === 'rolled_back').length,
      failed: eligible.filter((install) => !migrated(install) && install.migration?.outcome === 'failed').length,
      reasons: migrationReasons,
    },
    daily,
    errors,
    durations: {
      startupMsAvg: startup.count ? Math.round(startup.sum / startup.count) : null,
      prepMsAvg: prep.count ? Math.round(prep.sum / prep.count) : null,
      startupMsP90: percentile(startup.hist, startup.count, 0.9),
      prepMsP90: percentile(prep.hist, prep.count, 0.9),
    },
    installs: [...all]
      .reverse() // most recently updated first when two installs share the same lastSeen
      .sort((a, b) => Date.parse(b.lastSeen) - Date.parse(a.lastSeen))
      .slice(0, MAX_LIST)
      .map((install) => ({
        id: install.id.slice(0, 8),
        player: install.player,
        launcher: install.launcher,
        version: install.version,
        channel: install.channel,
        os: install.os,
        osVersion: install.osVersion,
        arch: install.arch,
        lastSeen: install.lastSeen,
        probe: install.probe ? { ok: install.probe.ok, reason: install.probe.reason, target: install.probe.target } : null,
        migration: install.migration
          ? { outcome: install.migration.outcome, step: install.migration.step, reason: install.migration.reason, target: install.migration.target }
          : null,
      })),
  };
}

// ---------------------------------------------------------------------------
// Persistence (encrypted file in the data folder + GitHub through storage.js, debounced)
// ---------------------------------------------------------------------------

function encrypt(text) {
  const iv = crypto.randomBytes(12);
  const cipher = crypto.createCipheriv('aes-256-gcm', key, iv);
  const body = Buffer.concat([cipher.update(text, 'utf8'), cipher.final()]);
  return Buffer.concat([iv, cipher.getAuthTag(), body]);
}

function decrypt(buffer) {
  const decipher = crypto.createDecipheriv('aes-256-gcm', key, buffer.subarray(0, 12));
  decipher.setAuthTag(buffer.subarray(12, 28));
  return Buffer.concat([decipher.update(buffer.subarray(28)), decipher.final()]).toString('utf8');
}

function snapshot() {
  return JSON.stringify({ ...data, installs: Object.fromEntries(installs) });
}

function load(json) {
  const parsed = JSON.parse(json);
  data = { ...empty(), ...parsed, installs: {} };
  data.days = dict(parsed.days);
  data.errors = dict();
  for (const [code, meta] of Object.entries(parsed.errors || {})) if (ERROR_CODE.test(code) && meta) data.errors[code] = meta;
  for (const [day, value] of Object.entries(data.days)) {
    const codes = dict();
    for (const [code, count] of Object.entries(value?.errorCodes || {})) if (ERROR_CODE.test(code) && Number.isFinite(count)) codes[code] = count;
    data.days[day] = { ...emptyDay(), ...value, errorCodes: codes };
  }
  const entries = Object.entries(parsed.installs || {})
    .filter(([id, install]) => UUID_V4.test(id) && install && typeof install.lastSeen === 'string')
    .sort((a, b) => Date.parse(a[1].lastSeen) - Date.parse(b[1].lastSeen));
  installs = new Map(entries.slice(-MAX_INSTALLS));
}

/**
 * dataDir: the website's data folder (already restored from GitHub). secret: encryption secret (without one the
 * telemetry still works but only in memory). save(relative, buffer): keeps the file on GitHub (or null).
 */
function init({ dataDir, secret, save }) {
  file = path.join(dataDir, FILE);
  key = secret ? crypto.scryptSync(secret, 'atm-telemetry', 32) : null;
  persist = save || null;
  if (key && fs.existsSync(file)) {
    try {
      load(decrypt(fs.readFileSync(file)));
    } catch {
      console.warn('Télémétrie du launcher illisible (mot de passe changé ?) : de nouvelles stats commencent.');
    }
  }
  purge();
}

function changed() {
  dirty = true;
  githubDirty = true;
  if (!timer) {
    timer = setTimeout(() => writeDisk(), FLUSH_DELAY);
    timer.unref?.();
  }
  if (!githubTimer && persist) {
    githubTimer = setTimeout(() => flush().catch(() => {}), GITHUB_DELAY);
    githubTimer.unref?.();
  }
}

/** Writes the pending changes to the data folder (no GitHub commit). Returns the written buffer, or null. */
function writeDisk() {
  clearTimeout(timer);
  timer = null;
  if (!dirty) return null;
  dirty = false;
  purge();
  if (!key || !file) return null;
  const buffer = encrypt(snapshot());
  try {
    fs.writeFileSync(file, buffer);
  } catch (err) {
    console.error(`Télémétrie non enregistrée : ${err.message}`);
    return null;
  }
  return buffer;
}

/** Writes the pending changes now, to disk and to GitHub (every GITHUB_DELAY, and when the website stops). */
async function flush() {
  clearTimeout(githubTimer);
  githubTimer = null;
  const pushed = githubDirty;
  githubDirty = false;
  writeDisk();
  if (!pushed || !persist || !key || !file) return;
  let buffer;
  try {
    buffer = fs.readFileSync(file);
  } catch {
    return;
  }
  await persist(FILE, buffer).catch((err) => console.error(`Télémétrie non sauvegardée sur GitHub : ${err.message}`));
}

// The day changes even without events: purge old data once a day.
setInterval(purge, DAY).unref();

// ---------------------------------------------------------------------------
// HTTP (POST /api/launcher/telemetry)
// ---------------------------------------------------------------------------

function httpError(status, message) {
  return Object.assign(new Error(message), { status });
}

/** Reads the body, refusing it as soon as it goes over MAX_BODY bytes. */
async function readBody(req) {
  const declared = Number(req.headers['content-length']);
  if (declared > MAX_BODY) throw httpError(413, 'Requête trop grande');
  const chunks = [];
  let size = 0;
  for await (const chunk of req) {
    size += chunk.length;
    if (size > MAX_BODY) throw httpError(413, 'Requête trop grande');
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}

/**
 * Handles one telemetry request. ip is only used for the rate limit. Throws errors with a status
 * (400, 413, 429); on success the caller answers 204.
 */
async function receive(req, ip) {
  // JSON only: an HTML form (or a "simple" cross-site request) can't send application/json.
  const type = String(req.headers['content-type'] || '').split(';')[0].trim().toLowerCase();
  if (type !== 'application/json') throw httpError(400, 'Content-Type application/json requis');
  if (!allow(ip)) throw httpError(429, 'Trop de requêtes');
  const body = await readBody(req);
  let parsed;
  try {
    parsed = JSON.parse(body.toString('utf8'));
  } catch {
    throw httpError(400, 'JSON invalide');
  }
  const event = validate(parsed);
  if (!installs.has(event.installId) && !allowNewInstall(ip)) throw httpError(429, 'Trop de nouvelles installations');
  record(event);
}

// For the tests only: a fake clock and a clean state.
function _reset({ clock } = {}) {
  now = clock || (() => Date.now());
  rates = new Map();
  newInstalls = new Map();
  newToday = { day: null, count: 0 };
  installs = new Map();
  data = empty();
  clearTimeout(timer);
  timer = null;
  dirty = false;
  clearTimeout(githubTimer);
  githubTimer = null;
  githubDirty = false;
  file = null;
  key = null;
  persist = null;
}

module.exports = {
  init, receive, validate, allow, allowNewInstall, record, stats, purge, flush, writeDisk, readBody, cleanText, FILE,
  MAX_BODY, MAX_INSTALLS, RATE_LIMIT, NEW_INSTALLS_PER_IP, NEW_INSTALLS_PER_DAY, MAX_RATE_ENTRIES, FLUSH_DELAY, GITHUB_DELAY,
  _reset, _state: () => ({ installs, data, dirty, githubDirty, timer: Boolean(timer), githubTimer: Boolean(githubTimer), rates, newInstalls }),
};
