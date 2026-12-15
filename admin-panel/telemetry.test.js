// Unit tests for telemetry.js (no dependencies):  node admin-panel/telemetry.test.js
const assert = require('assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { Readable } = require('stream');
const telemetry = require('./telemetry');

const DAY = 86_400_000;
let clock = Date.parse('2026-12-15T12:00:00Z');
const tick = (ms) => { clock += ms; };
const reset = () => {
  clock = Date.parse('2026-12-15T12:00:00Z');
  telemetry._reset({ clock: () => clock });
};

const ID = '3f2b8c1e-9a4d-4f6b-8e2a-1c5d7e9f0a1b';
const id = (n) => `${String(n).padStart(8, '0')}-9a4d-4f6b-8e2a-1c5d7e9f0a1b`;
const base = (overrides = {}) => ({
  installId: ID,
  launcher: 'electron',
  version: '1.5.1',
  channel: 'official',
  os: 'windows',
  osVersion: '10.0.22631',
  arch: 'x64',
  event: 'start',
  data: { startupMs: 1200 },
  ...overrides,
});

const tests = [];
const test = (name, fn) => tests.push([name, fn]);
const rejects = (body, pattern) => assert.throws(() => telemetry.validate(body), (err) => err.status === 400 && (!pattern || pattern.test(err.message)));

function fakeReq(body, headers = { 'content-type': 'application/json' }) {
  const buffer = Buffer.isBuffer(body) ? body : Buffer.from(typeof body === 'string' ? body : JSON.stringify(body));
  const req = Readable.from([buffer.subarray(0, 1000), buffer.subarray(1000)].filter((b) => b.length));
  req.headers = headers;
  return req;
}

// --- validation -------------------------------------------------------------

test('accepts every event type of the contract', () => {
  reset();
  const ok = [
    base(),
    base({ data: {} }),
    base({ data: undefined }),
    base({ player: 'Steve_01', launcher: 'rust', version: '2.0.0-dev', channel: 'beta', os: 'linux', arch: 'x86_64' }),
    base({ event: 'probe', data: { target: '2.0.0-dev', ok: true } }),
    base({ event: 'probe', data: { target: '2.0.0', ok: false, reason: 'exit code 1' } }),
    base({ event: 'migration', data: { target: '2.0.0', outcome: 'success' } }),
    base({ event: 'migration', data: { target: '2.0.0', outcome: 'rolled_back', step: 'swap', reason: 'EBUSY' } }),
    base({ event: 'launch', data: { prepMs: 3_600_000, solo: true } }),
    base({ event: 'error', data: { code: 'E_NET', message: 'timeout' } }),
    base({ os: 'macos', player: null }),
  ];
  for (const body of ok) telemetry.validate(body);
});

test('normalizes: trims, lower-cases the id, truncates free text', () => {
  const event = telemetry.validate(base({
    installId: ID.toUpperCase(),
    osVersion: '  Windows 11\n ',
    event: 'error',
    data: { code: ' E1 ', message: 'x'.repeat(500) },
  }));
  assert.strictEqual(event.installId, ID);
  assert.strictEqual(event.osVersion, 'Windows 11');
  assert.strictEqual(event.data.code, 'E1');
  assert.strictEqual(event.data.message.length, 200);
  const probe = telemetry.validate(base({ event: 'probe', data: { target: '2.0.0', ok: false, reason: 'r'.repeat(300) } }));
  assert.strictEqual(probe.data.reason.length, 120);
});

test('rejects unknown keys, wrong types and bad values', () => {
  rejects(null);
  rejects([]);
  rejects('x');
  rejects(base({ extra: 1 }), /inconnu/);
  rejects(base({ data: { startupMs: 1, foo: 2 } }), /inconnu/);
  rejects(base({ installId: 'not-a-uuid' }));
  rejects(base({ installId: '3f2b8c1e-9a4d-1f6b-8e2a-1c5d7e9f0a1b' })); // v1, not v4
  rejects(base({ installId: undefined }));
  rejects(base({ player: 'bad name' }));
  rejects(base({ player: 'a'.repeat(17) }));
  rejects(base({ player: 42 }));
  rejects(base({ launcher: 'java' }));
  rejects(base({ version: '1.5' }));
  rejects(base({ version: '1.5.1-beta' }));
  rejects(base({ version: 151 }));
  rejects(base({ channel: 'dev' }));
  rejects(base({ os: 'Windows' }));
  rejects(base({ osVersion: 'x'.repeat(65) }));
  rejects(base({ osVersion: 10 }));
  rejects(base({ arch: 'x'.repeat(17) }));
  rejects(base({ arch: undefined }));
  rejects(base({ event: 'crash' }));
  rejects(base({ data: [] }));
  rejects(base({ data: 'x' }));
  rejects(base({ data: { startupMs: -1 } }));
  rejects(base({ data: { startupMs: 600_001 } }));
  rejects(base({ data: { startupMs: 1.5 } }));
  rejects(base({ data: { startupMs: '100' } }));
  rejects(base({ event: 'launch', data: { prepMs: 3_600_001 } }));
  rejects(base({ event: 'launch', data: { solo: 'yes' } }));
  rejects(base({ event: 'probe', data: { ok: true } }), /requis/);
  rejects(base({ event: 'probe', data: { target: '2.0.0' } }), /requis/);
  rejects(base({ event: 'probe', data: { target: 'latest', ok: true } }));
  rejects(base({ event: 'migration', data: { target: '2.0.0', outcome: 'done' } }));
  rejects(base({ event: 'migration', data: { target: '2.0.0', outcome: 'failed', step: 's'.repeat(41) } }));
  rejects(base({ event: 'error', data: {} }), /requis/);
  rejects(base({ event: 'error', data: { code: 'c'.repeat(41) } }));
  rejects(base({ event: 'error', data: { code: 'E', message: 5 } }));
  rejects(base({ event: 'start', data: { code: 'E' } }), /inconnu/); // keys of another event
});

// --- HTTP body handling -----------------------------------------------------

test('receive: requires application/json, limits the body, rejects bad JSON', async () => {
  reset();
  await telemetry.receive(fakeReq(base()), '1.2.3.4');
  await telemetry.receive(fakeReq(base(), { 'content-type': 'application/json; charset=utf-8' }), '1.2.3.4');
  const status = async (req) => telemetry.receive(req, '1.2.3.4').then(() => 204, (err) => err.status);
  assert.strictEqual(await status(fakeReq(base(), { 'content-type': 'text/plain' })), 400);
  assert.strictEqual(await status(fakeReq(base(), { 'content-type': 'application/x-www-form-urlencoded' })), 400);
  assert.strictEqual(await status(fakeReq(base(), {})), 400);
  assert.strictEqual(await status(fakeReq('{not json')), 400);
  // Over 4096 bytes while streaming (no Content-Length), and with a declared Content-Length
  assert.strictEqual(await status(fakeReq(Buffer.alloc(5000, 32))), 413);
  assert.strictEqual(await status(fakeReq('{}', { 'content-type': 'application/json', 'content-length': '5000' })), 413);
  assert.strictEqual(telemetry._state().installs.size, 1);
});

// --- rate limit -------------------------------------------------------------

test('rate limit: 60 per minute per IP, then reset after the window', () => {
  reset();
  for (let i = 0; i < telemetry.RATE_LIMIT; i += 1) assert.ok(telemetry.allow('10.0.0.1'));
  assert.ok(!telemetry.allow('10.0.0.1'));
  assert.ok(telemetry.allow('10.0.0.2'), 'other IPs are not affected');
  tick(60_001);
  assert.ok(telemetry.allow('10.0.0.1'));
});

test('rate limit applies to receive with 429', async () => {
  reset();
  for (let i = 0; i < 60; i += 1) await telemetry.receive(fakeReq(base()), '9.9.9.9');
  await assert.rejects(telemetry.receive(fakeReq(base()), '9.9.9.9'), (err) => err.status === 429);
});

// --- aggregation and stats ----------------------------------------------------

test('aggregation and stats shape', () => {
  reset();
  const send = (overrides) => telemetry.record(telemetry.validate(base(overrides)));
  // Install A: Electron, probe OK, then migrated to Rust (same id)
  send({ installId: id(1), player: 'Alice' });
  send({ installId: id(1), event: 'probe', data: { target: '2.0.0-dev', ok: true } });
  send({ installId: id(1), event: 'migration', data: { target: '2.0.0', outcome: 'success' } });
  send({ installId: id(1), launcher: 'rust', version: '2.0.0', event: 'start', data: { startupMs: 800 } });
  // Install B: Electron, probe failed, migration rolled back
  send({ installId: id(2), player: 'Bob', event: 'probe', data: { target: '2.0.0-dev', ok: false, reason: 'antivirus' } });
  send({ installId: id(2), event: 'migration', data: { target: '2.0.0', outcome: 'rolled_back', step: 'swap', reason: 'EBUSY' } });
  // Install C: Electron, probe failed with the same reason, signed out on the next event (keeps its name)
  send({ installId: id(3), player: 'Carl', os: 'linux', arch: 'x64', event: 'probe', data: { target: '2.0.0-dev', ok: false, reason: 'antivirus' } });
  send({ installId: id(3), os: 'linux', arch: 'x64', event: 'launch', data: { prepMs: 20_000, solo: false } });
  send({ installId: id(3), os: 'linux', arch: 'x64', event: 'error', data: { code: 'E_NET', message: 'first' } });
  send({ installId: id(3), os: 'linux', arch: 'x64', event: 'error', data: { code: 'E_NET', message: 'second' } });
  send({ installId: id(3), os: 'linux', arch: 'x64', event: 'error', data: { code: 'E_DISK' } });
  // Install D: seen 10 days ago only, Electron beta, migration failed
  tick(-10 * DAY);
  send({ installId: id(4), channel: 'beta', event: 'migration', data: { target: '2.0.0-dev', outcome: 'failed', step: 'download' } });
  tick(10 * DAY);

  const s = telemetry.stats();
  assert.deepStrictEqual(Object.keys(s), ['generatedAt', 'active', 'versions', 'os', 'probe', 'migration', 'daily', 'errors', 'durations', 'installs']);
  assert.deepStrictEqual(s.active, { d1: 3, d7: 3, d30: 4 });
  assert.deepStrictEqual(s.versions, [
    { launcher: 'electron', version: '1.5.1', channel: 'official', count: 2 },
    { launcher: 'electron', version: '1.5.1', channel: 'beta', count: 1 },
    { launcher: 'rust', version: '2.0.0', channel: 'official', count: 1 },
  ]);
  assert.deepStrictEqual(s.os, [{ os: 'windows', arch: 'x64', count: 3 }, { os: 'linux', arch: 'x64', count: 1 }]);
  assert.deepStrictEqual(s.probe, { ok: 1, fail: 2, reasons: [{ reason: 'antivirus', count: 2, players: ['Bob', 'Carl'] }] });
  assert.deepStrictEqual(
    { ...s.migration, reasons: undefined },
    { electron: 4, probedOk: 1, migrated: 1, rolledBack: 1, failed: 1, reasons: undefined },
  );
  assert.deepStrictEqual(s.migration.reasons, [{ reason: 'EBUSY', count: 1 }, { reason: 'download', count: 1 }]);

  assert.strictEqual(s.daily.length, 30);
  assert.strictEqual(s.daily[29].date, '2026-12-15');
  assert.strictEqual(s.daily[0].date, '2026-11-16');
  assert.deepStrictEqual(s.daily[29], { date: '2026-12-15', starts: 2, launches: 1, errors: 3, probes: 3, migrations: 2, active: 3 });
  assert.deepStrictEqual(s.daily[19], { date: '2026-12-05', starts: 0, launches: 0, errors: 0, probes: 0, migrations: 1, active: 1 });
  assert.strictEqual(s.daily.reduce((n, d) => n + d.starts, 0), 2);

  assert.strictEqual(s.errors[0].code, 'E_NET');
  assert.strictEqual(s.errors[0].count, 2);
  assert.strictEqual(s.errors[0].lastMessage, 'second');
  assert.ok(s.errors[0].lastAt);
  assert.deepStrictEqual({ ...s.errors[1], lastAt: null }, { code: 'E_DISK', count: 1, lastMessage: null, lastAt: null });

  assert.strictEqual(s.durations.startupMsAvg, 1000); // (1200 + 800) / 2
  assert.strictEqual(s.durations.prepMsAvg, 20_000);
  assert.ok(s.durations.startupMsP90 >= 800 && s.durations.startupMsP90 <= 1500);
  assert.ok(s.durations.prepMsP90 > 15_000 && s.durations.prepMsP90 <= 20_000);

  assert.strictEqual(s.installs.length, 4);
  assert.deepStrictEqual(s.installs[0], {
    id: '00000003', player: 'Carl', launcher: 'electron', version: '1.5.1', channel: 'official', os: 'linux',
    osVersion: '10.0.22631', arch: 'x64', lastSeen: s.installs[0].lastSeen,
    probe: { ok: false, reason: 'antivirus', target: '2.0.0-dev' }, migration: null,
  });
  assert.strictEqual(s.installs[3].id, '00000004');
  assert.deepStrictEqual(s.installs[3].migration, { outcome: 'failed', step: 'download', reason: null, target: '2.0.0-dev' });
  const a = s.installs.find((i) => i.id === '00000001');
  assert.strictEqual(a.launcher, 'rust');
  assert.strictEqual(a.player, 'Alice');
  JSON.stringify(s);
});

test('empty stats are well formed', () => {
  reset();
  const s = telemetry.stats();
  assert.deepStrictEqual(s.active, { d1: 0, d7: 0, d30: 0 });
  assert.deepStrictEqual(s.durations, { startupMsAvg: null, prepMsAvg: null, startupMsP90: null, prepMsP90: null });
  assert.strictEqual(s.daily.length, 30);
  assert.ok(s.daily.every((d) => d.starts === 0 && d.active === 0));
  assert.deepStrictEqual(s.installs, []);
});

test('funnel: a Rust install whose first event is its migration report counts as migrated', () => {
  reset();
  telemetry.record(telemetry.validate(base({ launcher: 'rust', version: '2.0.0-dev', channel: 'beta', event: 'migration', data: { target: '2.0.0-dev', outcome: 'success' } })));
  const m = telemetry.stats().migration;
  assert.strictEqual(m.electron, 1);
  assert.strictEqual(m.migrated, 1);
});

test('P90 from the histogram', () => {
  reset();
  for (let i = 1; i <= 100; i += 1) telemetry.record(telemetry.validate(base({ installId: id(i), data: { startupMs: i * 100 } })));
  const { startupMsP90, startupMsAvg } = telemetry.stats().durations;
  assert.strictEqual(startupMsAvg, 5050);
  assert.ok(startupMsP90 >= 8000 && startupMsP90 <= 10_000, String(startupMsP90)); // true P90 = 9000
});

test('installs are capped (least recently seen dropped) and the list is limited to 300', () => {
  reset();
  for (let i = 0; i < telemetry.MAX_INSTALLS + 5; i += 1) {
    telemetry.record(telemetry.validate(base({ installId: id(i) })));
    if (i % 1000 === 0) tick(1);
  }
  const { installs } = telemetry._state();
  assert.strictEqual(installs.size, telemetry.MAX_INSTALLS);
  assert.ok(!installs.has(id(0)) && !installs.has(id(4)) && installs.has(id(5)));
  const s = telemetry.stats();
  assert.strictEqual(s.installs.length, 300);
  assert.strictEqual(s.installs[0].id, String(telemetry.MAX_INSTALLS + 4).padStart(8, '0'));
  assert.strictEqual(s.daily[29].active, telemetry.MAX_INSTALLS + 5); // counted when first seen today
});

test('daily active counts each install once per day', () => {
  reset();
  for (let i = 0; i < 5; i += 1) telemetry.record(telemetry.validate(base()));
  assert.strictEqual(telemetry.stats().daily[29].active, 1);
  tick(DAY);
  telemetry.record(telemetry.validate(base()));
  const s = telemetry.stats();
  assert.strictEqual(s.daily[29].active, 1);
  assert.strictEqual(s.daily[28].active, 1);
  assert.strictEqual(s.daily[28].starts, 5);
});

// --- purge and persistence ----------------------------------------------------

test('purge drops days and installs older than 90 days', () => {
  reset();
  telemetry.record(telemetry.validate(base({ installId: id(1), event: 'error', data: { code: 'OLD' } })));
  tick(50 * DAY);
  telemetry.record(telemetry.validate(base({ installId: id(2) })));
  tick(41 * DAY);
  telemetry.purge();
  const { installs, data } = telemetry._state();
  assert.deepStrictEqual([...installs.keys()], [id(2)]);
  assert.deepStrictEqual(Object.keys(data.days), ['2027-02-03']);
  assert.ok(!data.errors.OLD);
});

test('persistence: debounced, encrypted, restored on init', async () => {
  reset();
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'telemetry-test-'));
  const saved = [];
  telemetry.init({ dataDir: dir, secret: 'testtest123', save: async (name, buffer) => saved.push([name, buffer]) });
  telemetry.record(telemetry.validate(base({ player: 'Alice' })));
  telemetry.record(telemetry.validate(base({ event: 'launch', data: { prepMs: 5000 } })));
  assert.ok(telemetry._state().timer, 'a flush is scheduled');
  assert.strictEqual(saved.length, 0, 'nothing written before the delay');
  await telemetry.flush();
  assert.strictEqual(saved.length, 1);
  assert.strictEqual(saved[0][0], 'telemetry.enc');
  const raw = fs.readFileSync(path.join(dir, 'telemetry.enc'));
  assert.ok(!raw.toString('latin1').includes('Alice'), 'stored encrypted');
  await telemetry.flush();
  assert.strictEqual(saved.length, 1, 'no write without changes');

  const before = telemetry.stats();
  telemetry._reset({ clock: () => clock });
  telemetry.init({ dataDir: dir, secret: 'testtest123', save: null });
  const after = telemetry.stats();
  assert.deepStrictEqual(after.installs, before.installs);
  assert.deepStrictEqual(after.daily, before.daily);
  assert.strictEqual(after.durations.prepMsAvg, 5000);
  // Wrong secret: starts empty instead of crashing
  telemetry._reset({ clock: () => clock });
  const warn = console.warn;
  console.warn = () => {};
  telemetry.init({ dataDir: dir, secret: 'another-secret', save: null });
  console.warn = warn;
  assert.strictEqual(telemetry.stats().installs.length, 0);
  fs.rmSync(dir, { recursive: true, force: true });
});

// --- abuse bounds (review fixes) -------------------------------------------------

test('new installs are capped per IP per day and in all; known installs are never refused', async () => {
  reset();
  const send = (n, ip) => telemetry.receive(fakeReq(base({ installId: id(n) })), ip);
  for (let n = 0; n < telemetry.NEW_INSTALLS_PER_IP; n += 1) await send(n, '1.1.1.1');
  await assert.rejects(send(999, '1.1.1.1'), (err) => err.status === 429);
  await send(0, '1.1.1.1'); // an install already known still reports
  await send(1000, '2.2.2.2'); // another IP is not affected
  tick(DAY);
  await send(1001, '1.1.1.1'); // next day: allowed again
  reset();
  let accepted = 0;
  for (let n = 0; n < telemetry.NEW_INSTALLS_PER_DAY + 20; n += 1) {
    try {
      await telemetry.receive(fakeReq(base({ installId: id(n) })), `10.0.${n >> 8}.${n & 255}`);
      accepted += 1;
    } catch (err) {
      assert.strictEqual(err.status, 429);
    }
  }
  assert.strictEqual(accepted, telemetry.NEW_INSTALLS_PER_DAY);
});

test('rate limit map: when full, the oldest IPs are dropped instead of refusing every new IP', () => {
  reset();
  for (let n = 0; n < telemetry.MAX_RATE_ENTRIES + 10; n += 1) assert.ok(telemetry.allow(`ip-${n}`));
  assert.ok(telemetry._state().rates.size <= telemetry.MAX_RATE_ENTRIES);
  assert.ok(telemetry.allow('legit-new-ip'));
});

test('error codes: restricted characters, Object.prototype names stay plain counters', () => {
  reset();
  rejects(base({ event: 'error', data: { code: 'a b' } }), /code/);
  rejects(base({ event: 'error', data: { code: 'évil' } }), /code/);
  for (const code of ['constructor', 'toString', 'hasOwnProperty', '__proto__', 'constructor']) {
    telemetry.record(telemetry.validate(base({ event: 'error', data: { code, message: 'x' } })));
  }
  const { errors } = telemetry.stats();
  assert.deepStrictEqual(errors.map((e) => [e.code, e.count]), [['constructor', 2], ['__proto__', 1], ['hasOwnProperty', 1], ['toString', 1]]);
  assert.ok(errors.every((e) => e.lastMessage === 'x'));
  assert.strictEqual(Object.getPrototypeOf(telemetry._state().data.errors), null);
});

test('free text: bidi overrides and zero-width characters are removed', () => {
  assert.strictEqual(telemetry.cleanText(' \u202eev\u200bil\u2066\ufeff '), 'evil');
  const e = telemetry.validate(base({ event: 'probe', data: { target: '2.0.0', ok: false, reason: '\u202eSHA\u200d' } }));
  assert.strictEqual(e.data.reason, 'SHA');
});

test('persistence: disk at most every minute, GitHub only every 10 minutes', async () => {
  reset();
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'telemetry-test-'));
  const saved = [];
  telemetry.init({ dataDir: dir, secret: 'testtest123', save: async (name, buffer) => saved.push([name, buffer]) });
  telemetry.record(telemetry.validate(base()));
  assert.ok(telemetry._state().timer && telemetry._state().githubTimer);
  assert.ok(telemetry.writeDisk(), 'the disk write happens');
  assert.ok(fs.existsSync(path.join(dir, 'telemetry.enc')));
  assert.strictEqual(saved.length, 0, 'no GitHub commit with the disk write');
  telemetry.record(telemetry.validate(base({ event: 'launch', data: {} })));
  await telemetry.flush(); // the 10 minute timer (or the website stopping)
  assert.strictEqual(saved.length, 1);
  await telemetry.flush();
  assert.strictEqual(saved.length, 1);
  assert.ok(telemetry.GITHUB_DELAY >= 10 * 60_000 && telemetry.FLUSH_DELAY <= 60_000);
  fs.rmSync(dir, { recursive: true, force: true });
});

(async () => {
  let failed = 0;
  for (const [name, fn] of tests) {
    try {
      await fn();
      console.log(`ok   ${name}`);
    } catch (err) {
      failed += 1;
      console.log(`FAIL ${name}\n${err.stack}`);
    }
  }
  telemetry._reset();
  console.log(`\n${tests.length - failed}/${tests.length} tests réussis`);
  process.exit(failed ? 1 : 0);
})();
