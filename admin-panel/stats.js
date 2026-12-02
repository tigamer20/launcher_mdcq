// Player stats for the "Stats" tab, without any mod on the server and without the server agent:
// - play time: this website asks the Minecraft server who is online every minute (like the server list in the game)
//   and adds one minute to each player it sees. The server only shows 12 names at a time, so above 12 players
//   online the count is approximate. Nothing is counted while Render has put the website to sleep (the launchers
//   keep it awake while someone plays through them).
// - deaths and advancements: the launcher reads its player's game chat and sends them here, checked with Mojang
//   like the "Joueurs" tab (see players.js), so a player can only send their own.
//
// Saved encrypted like the players list (the admin-data branch is in a public repository).
const crypto = require('crypto');
const fs = require('fs');
const path = require('path');

const FILE = 'stats.enc';
const GITHUB_DELAY = 10 * 60_000; // play time changes every minute: at most one GitHub commit every 10 minutes
const MAX_RECENT = 60; // recent deaths and advancements kept
const MAX_CAUSES = 30; // different death causes kept per player

let data = empty();
let file = null;
let key = null;
let persist = null;
let pending = null;
let online = new Set(); // lower-case names online at the last check
let lastPoll = 0; // time of the last successful check
let server = { online: false, count: 0, max: 0, partial: false, checkedAt: null };

function empty() {
  return { since: new Date().toISOString(), players: {}, recent: [], peak: { count: 0, at: null } };
}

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

function init({ dataDir, secret, save }) {
  file = path.join(dataDir, FILE);
  key = secret ? crypto.scryptSync(secret, 'atm-stats', 32) : null;
  persist = save;
  if (!key || !fs.existsSync(file)) return;
  try {
    data = { ...empty(), ...JSON.parse(decrypt(fs.readFileSync(file))) };
  } catch {
    console.warn('Stats des joueurs illisibles (mot de passe changé ?) : de nouvelles stats commencent.');
  }
}

async function flush() {
  if (!pending) return;
  clearTimeout(pending);
  pending = null;
  if (!key || !persist || !fs.existsSync(file)) return;
  await persist(FILE, fs.readFileSync(file)).catch((err) => console.error(`Stats non sauvegardées sur GitHub : ${err.message}`));
}

function save() {
  if (!key) return;
  fs.writeFileSync(file, encrypt(JSON.stringify(data)));
  if (!pending) pending = setTimeout(flush, GITHUB_DELAY);
}

function player(name, uuid) {
  const id = String(name).toLowerCase();
  const p = data.players[id] || { name, minutes: 0, sessions: 0, deaths: 0, causes: {}, advancements: 0 };
  p.name = name;
  if (uuid) p.uuid = uuid;
  data.players[id] = p;
  return p;
}

/** One check of the server (the result of pingServer). Adds play time to everyone it sees. */
function poll(status) {
  const now = Date.now();
  server = { online: Boolean(status?.online), count: 0, max: 0, partial: false, checkedAt: new Date(now).toISOString() };
  if (!status?.online) {
    online = new Set();
    lastPoll = 0;
    return;
  }
  const names = (status.players?.list || []).filter((n) => /^[A-Za-z0-9_]{1,16}$/.test(n));
  server = { ...server, count: status.players.online, max: status.players.max, partial: status.players.online > names.length };
  // Minutes since the last check, but never more than 2: after a sleep of the website, nobody knows who played.
  const minutes = lastPoll ? Math.min(2, (now - lastPoll) / 60_000) : 1;
  const at = new Date(now).toISOString();
  const seen = new Set();
  for (const name of names) {
    const id = name.toLowerCase();
    seen.add(id);
    const p = player(name);
    p.minutes = Math.round((p.minutes + minutes) * 100) / 100;
    if (!online.has(id)) p.sessions += 1;
    p.firstOnline ||= at;
    p.lastOnline = at;
  }
  if (status.players.online > data.peak.count) data.peak = { count: status.players.online, at };
  online = seen;
  lastPoll = now;
  if (names.length || server.count) save();
}

const clean = (value, max) => String(value ?? '').replace(/§./g, '').replace(/[\u0000-\u001f]/g, '').trim().slice(0, max);

/** A launcher's report for its (Mojang-verified) player: { deaths: [cause], advancements: [name] }. */
function report(profile, { deaths, advancements }) {
  const list = (value) => (Array.isArray(value) ? value.slice(0, 50) : []);
  const p = player(profile.name, profile.id);
  const at = new Date().toISOString();
  for (const raw of list(deaths)) {
    const cause = clean(raw, 120) || 'mort';
    p.deaths += 1;
    p.lastDeath = at;
    p.causes[cause] = (p.causes[cause] || 0) + 1;
    data.recent.unshift({ kind: 'death', name: p.name, uuid: profile.id, text: cause, at });
  }
  // Keep the most frequent causes only
  const causes = Object.entries(p.causes).sort((a, b) => b[1] - a[1]);
  if (causes.length > MAX_CAUSES) p.causes = Object.fromEntries(causes.slice(0, MAX_CAUSES));
  for (const raw of list(advancements)) {
    const name = clean(raw, 80);
    if (!name) continue;
    p.advancements += 1;
    data.recent.unshift({ kind: 'advancement', name: p.name, uuid: profile.id, text: name, at });
  }
  data.recent.length = Math.min(data.recent.length, MAX_RECENT);
  save();
}

/** For the admin website. */
function list() {
  const players = Object.values(data.players)
    .map((p) => {
      const [topCause] = Object.entries(p.causes).sort((a, b) => b[1] - a[1]);
      return { ...p, causes: undefined, topCause: topCause ? { text: topCause[0], count: topCause[1] } : null, online: online.has(p.name.toLowerCase()) };
    })
    .sort((a, b) => b.minutes - a.minutes);
  return { enabled: Boolean(key), since: data.since, peak: data.peak, server, players, recent: data.recent };
}

/** "Remettre à zéro": everything starts again from now. */
function reset() {
  data = empty();
  online = new Set();
  save();
}

module.exports = { init, poll, report, list, reset, flush, FILE };
