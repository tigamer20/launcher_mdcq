// Electron main process: creates the window and connects the UI to the launcher logic.
const crypto = require('crypto');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { app, BrowserWindow, ipcMain, shell } = require('electron');
const auth = require('./auth');
const files = require('./sync');
const { pingServer } = require('./status');
const minecraft = require('./minecraft');
const modpack = require('./modpack');
const themesCore = require('../renderer/themes-core');
const { describe } = require('./progress');
const updater = require('./updater');
const legacy = require('./legacy');
const presence = require('./presence');
const gamestats = require('./gamestats');
const control = require('./control');
const discord = require('./discord');
const bridge = require('./bridge');
const telemetry = require('./telemetry');

const config = require('../../launcher.config.json');
// Version of the files actually running (they can come from an update, see src/bootstrap.js).
const { version: VERSION, releaseName: RELEASE_NAME } = require('../../package.json'); // "1.0.0", "Sweet Minecraft Treat"
// ATM_SERVER_URL lets you test against a local admin panel without editing the config.
const SERVER_URL = process.env.ATM_SERVER_URL || config.serverUrl;
// Shared files (Java, Minecraft, NeoForge, assets) in ROOT; each season gets its own game folder
// (mods, configs, saves...) in ROOT/instances/<season>, so a new season starts clean.
const ROOT = path.join(app.getPath('appData'), '.atm');
const instanceDir = (season) =>
  path.join(ROOT, 'instances', String(season || 'Saison 3').toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'saison-3');
const settingsFile = () => path.join(app.getPath('userData'), 'settings.json');

let win;
let playing = false;
let readyAt = Date.now(); // app ready (set in whenReady): the "start" event measures until the window is shown

// Discord status: what the player is doing, with the server's player count from the last check (every 15 s).
const discordState = { season: null, players: null, game: null }; // game: { startedAt, noServer }
function updateDiscord() {
  const { season, players, game } = discordState;
  if (!game) return discord.setStatus({ details: 'Dans le launcher', state: season, players });
  discord.setStatus({
    details: game.noServer ? 'En jeu' : `En jeu sur ${season || 'le serveur'}`,
    state: game.noServer ? season : 'Sur le serveur',
    startedAt: game.startedAt,
    players: game.noServer ? null : players,
  });
}

function loadSettings() {
  // All the Mods 10 needs a lot of memory: 8 Go when the PC has 16 Go or more, 6 Go otherwise.
  const ramMb = os.totalmem() >= 15 * 1024 ** 3 ? 8192 : 6144;
  const defaults = { ramMb, hideOnLaunch: false, discordStatus: true, maximized: false, devTab: false, beta: { enabled: false, key: '' }, declinedBeta: null, liveSeen: null, background: 'carousel', backgroundChosen: false,
    // Hiver: only the gold flake counter is still used (5 unlock the Aurore palette)
    winter: { style: 'winter', effects: { snow: true, physics: true, pile: true, wind: true, aurora: true, frost: true, gold: true }, amount: 1, gold: 0 },
    // Paramètres > Effets visuels: the special theme chosen on the admin website, or the base look (renderer/themes-core.js)
    themeEffects: true };
  try {
    const raw = JSON.parse(fs.readFileSync(settingsFile(), 'utf8'));
    const saved = { ...defaults, ...raw };
    // Before « Effets visuels », a player who picked « Aucun » (or the old « Style de base ») keeps the effects off.
    saved.themeEffects = themesCore.themeEffects(raw);
    // The photo carousel is the default background. Before 1.3.1 every save also wrote background: 'default', so
    // only a background the player picked in Paramètres (backgroundChosen) is kept.
    if (!saved.backgroundChosen) saved.background = 'carousel';
    return saved;
  } catch {
    return defaults;
  }
}

function createWindow() {
  win = new BrowserWindow({
    width: 1000,
    height: 620,
    minWidth: 860,
    minHeight: 540,
    frame: false,
    backgroundColor: '#0f1117',
    show: false,
    webPreferences: {
      preload: path.join(__dirname, '..', 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
    },
  });
  win.loadFile(path.join(__dirname, '..', 'renderer', 'index.html'));
  win.once('ready-to-show', () => {
    const settings = loadSettings();
    if (settings.maximized) win.maximize(); // opens the way the player left it
    win.show();
    telemetry.track('start', { startupMs: Date.now() - readyAt });
    // Silent compatibility test of the new (Rust) launcher, in the background once the window is up: at most once
    // a day per build, never while a game is being installed or launched, never replaces anything (bridge.js).
    setTimeout(() => {
      bridge.maybeProbe({ version: VERSION, repo: config.updateRepo, loadSettings, saveSettings, isBusy: () => playing, telemetry });
    }, 20_000);
    discord.setEnabled(settings.discordStatus);
    updateDiscord();
    updater.confirmCurrentVersion(VERSION); // this version starts fine: keep it
    legacy.removeOldApp(); // the old ModdedQC app, replaced by ATM Launcher
    // A player already signed in shows up in the admin website's "Joueurs" tab when the launcher opens.
    if (auth.loadAccount()) {
      auth.refresh(config.azureClientId).then((account) => presence.report(SERVER_URL, account, 'open', VERSION)).catch(() => {});
    }
  });

  // Maximized or not is remembered for the next start.
  const onMaximizeChange = () => {
    win.webContents.send('maximized', win.isMaximized());
    saveSettings({ maximized: win.isMaximized() });
  };
  win.on('maximize', onMaximizeChange);
  win.on('unmaximize', onMaximizeChange);

  // Links in the news open in the normal web browser.
  win.webContents.setWindowOpenHandler(({ url }) => {
    if (url.startsWith('https://')) shell.openExternal(url);
    return { action: 'deny' };
  });
}

const status = (text, progress) => win?.webContents.send('status', { text, progress });

// ---------------------------------------------------------------------------
// IPC handlers (called from src/preload.js)
// ---------------------------------------------------------------------------

ipcMain.handle('init', () => {
  const account = auth.loadAccount();
  return {
    account: account && { name: account.name, uuid: account.uuid },
    settings: loadSettings(),
    maxRamMb: Math.floor(os.totalmem() / 1024 / 1024),
    version: VERSION,
    releaseName: RELEASE_NAME || null,
  };
});

// Called at startup and every 15 seconds so changes made on the admin website show up quickly.
// The Minecraft server's address from the last pack read: its status is checked on its own every 10 seconds
// (server-status below), straight from this PC, even when the website is slow or asleep.
let lastServer = null;
let lastOnline = null; // last "online" answer, kept through one failed check (a slow answer isn't a stopped server)
let failedChecks = 0;

async function serverStatus() {
  if (!lastServer?.host) return null;
  let status = await pingServer(lastServer.host, lastServer.port, { minecraftVersion: lastServer.minecraftVersion });
  if (status.online) {
    lastOnline = status;
    failedChecks = 0;
  } else if (lastOnline && ++failedChecks < 2) {
    status = lastOnline; // offline only after two checks in a row (about 10 seconds)
  }
  discordState.players = status?.online ? status.players : null;
  updateDiscord();
  return status;
}

ipcMain.handle('server-status', () => serverStatus().catch(() => null));

// ---------------------------------------------------------------------------
// Background carousel: photos chosen on the admin website (pack.gallery), kept on disk so they show at once
// ---------------------------------------------------------------------------

const PHOTO_FILE = /^[0-9a-f]{16}\.(jpg|png|webp)$/;
const PHOTO_TYPES = { jpg: 'image/jpeg', png: 'image/png', webp: 'image/webp' };
const photoCache = () => path.join(app.getPath('userData'), 'photos');

// Returns the photo as a data: URL (the window only shows local images), downloading it once.
ipcMain.handle('gallery-image', async (_event, file) => {
  if (!PHOTO_FILE.test(String(file))) return null;
  const local = path.join(photoCache(), file);
  try {
    if (!fs.existsSync(local)) {
      const res = await fetch(new URL(`gallery/${file}`, SERVER_URL), { signal: AbortSignal.timeout(60_000) });
      if (!res.ok) return null;
      fs.mkdirSync(photoCache(), { recursive: true });
      fs.writeFileSync(local, Buffer.from(await res.arrayBuffer()));
    }
    return `data:${PHOTO_TYPES[file.split('.').pop()]};base64,${fs.readFileSync(local).toString('base64')}`;
  } catch {
    return null;
  }
});

// Photos removed on the website are removed from the disk too.
ipcMain.handle('gallery-clean', (_event, keep) => {
  const wanted = new Set(Array.isArray(keep) ? keep : []);
  try {
    for (const name of fs.readdirSync(photoCache())) if (!wanted.has(name)) fs.rmSync(path.join(photoCache(), name), { force: true });
  } catch {
    // no photos yet
  }
});

// ---------------------------------------------------------------------------
// Images of the custom special themes (design/THEMES-V2.md): "theme-assets/<sha256>.<png|webp|jpg>" on the
// website, downloaded once into <userData>/theme-assets/ and checked against the hash in their name
// ---------------------------------------------------------------------------

const THEME_ASSET_MAX = 256 * 1024;
const THEME_ASSET_TYPES = { png: 'image/png', webp: 'image/webp', jpg: 'image/jpeg' };
const themeAssetCache = () => path.join(app.getPath('userData'), 'theme-assets');
const themeAssetDownloads = new Map(); // file name -> promise (one download per image even if asked twice)

// The bytes really are the image the name promises: right hash, right format, not too big.
function validThemeAsset(file, data) {
  const [hash, ext] = file.split('.');
  if (!data.length || data.length > THEME_ASSET_MAX) return false;
  if (crypto.createHash('sha256').update(data).digest('hex') !== hash) return false;
  if (ext === 'png') return data.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]));
  if (ext === 'jpg') return data[0] === 0xff && data[1] === 0xd8 && data[2] === 0xff;
  return data.subarray(0, 4).toString('latin1') === 'RIFF' && data.subarray(8, 12).toString('latin1') === 'WEBP';
}

async function themeAsset(file) {
  const local = path.join(themeAssetCache(), file);
  try {
    const cached = fs.readFileSync(local);
    if (validThemeAsset(file, cached)) return cached;
    fs.rmSync(local, { force: true });
  } catch {
    // not downloaded yet
  }
  const res = await fetch(new URL(`theme-assets/${file}`, SERVER_URL), { signal: AbortSignal.timeout(30_000) });
  if (!res.ok) return null;
  const data = Buffer.from(await res.arrayBuffer());
  if (!validThemeAsset(file, data)) return null;
  fs.mkdirSync(themeAssetCache(), { recursive: true });
  fs.writeFileSync(local, data);
  return data;
}

// Returns the image as a data: URL (the window only shows local images), or null: the layer is then skipped.
ipcMain.handle('theme-image', async (_event, imagePath) => {
  if (typeof imagePath !== 'string' || !themesCore.IMAGE.test(imagePath)) return null;
  const file = imagePath.slice('theme-assets/'.length);
  if (!themeAssetDownloads.has(file)) {
    themeAssetDownloads.set(file, themeAsset(file).catch(() => null).finally(() => themeAssetDownloads.delete(file)));
  }
  const data = await themeAssetDownloads.get(file);
  return data ? `data:${THEME_ASSET_TYPES[file.split('.').pop()]};base64,${data.toString('base64')}` : null;
});

// Images no custom theme of the pack uses any more are removed from the disk.
function cleanThemeAssets(themes) {
  const wanted = new Set(themes.custom.flatMap((c) => c.layers.filter((l) => l.image).map((l) => l.image.slice('theme-assets/'.length))));
  try {
    for (const name of fs.readdirSync(themeAssetCache())) if (!wanted.has(name)) fs.rmSync(path.join(themeAssetCache(), name), { force: true });
  } catch {
    // no images yet
  }
}

// "Proposer une photo": sent to the website, an admin approves or refuses it there.
ipcMain.handle('gallery-submit', async (_event, { name, bytes }) => {
  const data = Buffer.from(bytes || []);
  if (!data.length || data.length > 10 * 1024 * 1024) throw new Error('Photo trop grosse (10 Mo maximum)');
  const account = await auth.refresh(config.azureClientId);
  await presence.submitPhoto(SERVER_URL, account, String(name || 'Photo').slice(0, 80), data);
});

// An admin can log a player's account out from the website (✕ in the "Joueurs" tab): checked every minute.
let lastKickCheck = 0;
async function checkLoggedOut() {
  const account = auth.loadAccount();
  if (!account || !(await presence.loggedOut(SERVER_URL, account))) return false;
  auth.logout();
  win?.webContents.send('logged-out', 'Ton compte a été déconnecté par un administrateur. Reconnecte-toi pour jouer.');
  return true;
}

ipcMain.handle('pack', async () => {
  if (Date.now() - lastKickCheck > 60_000) {
    lastKickCheck = Date.now();
    checkLoggedOut();
  }
  try {
    const pack = await files.fetchManifest(SERVER_URL);
    lastServer = pack.server?.host ? { ...pack.server, minecraftVersion: pack.modpack?.minecraft || pack.versionId } : null;
    discordState.season = pack.season || 'Saison 3';
    const server = await serverStatus();
    const installed = modpack.installedState(instanceDir(pack.season));
    const themes = themesCore.sanitizeThemes(pack.themes);
    cleanThemeAssets(themes);
    return {
      name: pack.name,
      season: pack.season || 'Saison 3',
      version: pack.version,
      news: pack.news || [],
      server: pack.server,
      minecraft: pack.versionId,
      serverStatus: server,
      maintenance: pack.maintenance?.enabled ? pack.maintenance : null,
      themes, // special themes the admin turned on, their priority order and the custom themes
      gallery: Array.isArray(pack.gallery) ? pack.gallery.filter((p) => PHOTO_FILE.test(p.file)).map((p) => p.file) : [],
      live: pack.live?.enabled ? { kind: pack.live.kind, by: pack.live.by || '', message: pack.live.message || '', since: pack.live.since } : null,
      modpackHidden: Boolean(pack.modpackHidden), // hidden from the admin website
      modpack: pack.modpack
        ? { version: pack.modpack.version, minecraft: pack.modpack.minecraft, neoforge: pack.modpack.neoforge, size: pack.modpack.size }
        : null,
      // INSTALLER until the modpack has been installed once in this season's folder, then JOUER.
      installed: Boolean(installed),
      installedVersion: installed?.version || null,
    };
  } catch (err) {
    return { error: `Serveur de fichiers injoignable (${err.message})` };
  }
});

// ---------------------------------------------------------------------------
// Beta updates (hidden dev section, Ctrl+Shift+D)
// ---------------------------------------------------------------------------

// The beta key is set by the admins on the website; the website says if a key is right.
async function checkBetaKey(key) {
  const res = await fetch(new URL('api/beta/check', SERVER_URL), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ key }),
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `Erreur ${res.status}`);
  return Boolean(data.valid);
}

ipcMain.handle('beta-check-key', async (_event, key) => {
  try {
    return { valid: await checkBetaKey(String(key || '').trim()) };
  } catch (err) {
    return { valid: false, error: `Vérification impossible: ${err.message}` };
  }
});

ipcMain.handle('beta-set', (_event, beta) => {
  const settings = loadSettings();
  settings.beta = { enabled: Boolean(beta.enabled), key: String(beta.key || '').trim() };
  if (settings.beta.enabled) settings.declinedBeta = null; // ask again for the current beta
  saveSettings(settings);
});

// "Revenir à la version publique" (developer section, on a beta version): beta updates off, then the update window
// reinstalls the latest official version at the restart, even though it is older than the beta.
ipcMain.handle('leave-beta', () => {
  if (playing) return false;
  const settings = loadSettings();
  saveSettings({ beta: { ...settings.beta, enabled: false }, reinstallOfficial: true });
  app.relaunch();
  app.exit(0);
  return true;
});

// "Vérifier les mises à jour": restart through the update window.
ipcMain.handle('check-updates-now', () => {
  if (playing) return; // never close the launcher while the game or an installation runs
  app.relaunch();
  app.exit(0); // the startup update window installs the new version
});

// While the launcher stays open, look for a new launcher version: 5 minutes after opening, then every 8 minutes. When there is one, the window
// shows a small "Redémarrer" button next to the version (the update itself happens at the restart).
let announcedUpdate = null;
async function lookForLauncherUpdate() {
  if (!app.isPackaged && !process.env.ATM_FORCE_UPDATER) return;
  try {
    const settings = loadSettings();
    const beta = settings.beta.enabled && Boolean(settings.beta.key);
    const found = await updater.checkForUpdates({ repo: config.updateRepo, current: VERSION, beta });
    const target = found.beta && updater.versionOf(found.beta) !== settings.declinedBeta ? found.beta : found.official;
    if (!target || updater.versionOf(target) === announcedUpdate) return;
    announcedUpdate = updater.versionOf(target);
    win?.webContents.send('launcher-update', { version: announcedUpdate, label: updater.labelOf(target) });
  } catch {
    // GitHub unreachable: try again next time
  }
}

ipcMain.handle('login', async () => {
  const account = await auth.login(config.azureClientId, win);
  presence.report(SERVER_URL, account, 'login', VERSION); // shown in the admin website's "Joueurs" tab
  return { name: account.name, uuid: account.uuid };
});

ipcMain.handle('logout', () => auth.logout());

function saveSettings(settings) {
  fs.writeFileSync(settingsFile(), JSON.stringify({ ...loadSettings(), ...settings }));
}

ipcMain.handle('save-settings', (_event, settings) => {
  saveSettings(settings);
  if ('discordStatus' in settings) {
    discord.setEnabled(settings.discordStatus);
    updateDiscord();
  }
});

ipcMain.handle('return-to-rust', () => {
  saveSettings({ stayOnElectron: false });
  app.relaunch();
  app.exit(0);
});

// Settings > "Supprimer le modpack installé": empties this season's game folder, so the button becomes INSTALLER.
// keepPersonal keeps the player's worlds, screenshots, settings and maps. Java, Minecraft and NeoForge (shared by
// every season) stay, so installing again is quicker.
const PERSONAL = new Set(['saves', 'screenshots', 'schematics', 'options.txt', 'optionsof.txt', 'optionsshaders.txt', 'servers.dat', 'journeymap', 'XaeroWaypoints', 'XaeroWorldMap', 'shaderpacks', 'resourcepacks']);
ipcMain.handle('delete-modpack', async (_event, { keepPersonal = true } = {}) => {
  if (playing) throw new Error("Attends la fin de l'installation ou ferme le jeu avant de supprimer le modpack.");
  const pack = await files.fetchManifest(SERVER_URL).catch(() => ({}));
  const dir = instanceDir(pack.season);
  if (!fs.existsSync(dir)) return { deleted: 0 };
  let deleted = 0;
  for (const name of fs.readdirSync(dir)) {
    if (keepPersonal && PERSONAL.has(name)) continue;
    fs.rmSync(path.join(dir, name), { recursive: true, force: true, maxRetries: 3 });
    deleted++;
  }
  return { deleted };
});

ipcMain.handle('open-folder', async () => {
  const pack = await files.fetchManifest(SERVER_URL).catch(() => ({}));
  const dir = instanceDir(pack.season);
  fs.mkdirSync(dir, { recursive: true });
  shell.openPath(dir);
});

// Errors that are not launcher problems (maintenance, ...): shown to the player, not reported to the telemetry.
const expectedError = (message) => Object.assign(new Error(message), { expected: true });

// Uncaught installation/launch errors go to the admin website's "Launcher" tab with a short code.
function reportError(context, err) {
  const code = telemetry.errorCode(context, err);
  if (code) telemetry.track('error', { code, message: err?.message });
}

// Everything the game needs, in order: NeoForge (with Java + Minecraft), Minecraft's files, the modpack,
// then the extra files from the admin website. Already-installed parts are only checked, so this is also
// how updates are applied when the player clicks JOUER.
async function prepare(pack) {
  const send = (state) => {
    if (state.download) state.detail = describe(state.download);
    delete state.download;
    win?.webContents.send('status', state);
  };
  const mp = pack.modpack;
  if (!mp?.manifestUrl) throw expectedError("Le modpack n'est pas encore publié. Reviens un peu plus tard!");
  const gameDir = instanceDir(pack.season);
  fs.mkdirSync(gameDir, { recursive: true });

  send({ step: 'modpack', text: 'Lecture du modpack...', progress: null });
  const manifest = await modpack.fetchModpackManifest(mp.manifestUrl);

  const versionId = await minecraft.installNeoForge(
    ROOT,
    { minecraftVersion: manifest.minecraft, neoforgeVersion: manifest.neoforge },
    send,
  );
  const installed = await minecraft.install(ROOT, versionId, (text, progress, download) =>
    send({ step: 'minecraft', text, progress, download }),
  );
  await modpack.syncModpack(gameDir, manifest, send);
  await files.sync(gameDir, SERVER_URL, pack, (text, progress) => send({ step: 'files', text, progress }));
  return { installed, gameDir };
}

// allowMaintenance: the developer section can still start the game (without the server) to test the modpack.
async function loadPackForGame({ allowMaintenance = false } = {}) {
  const pack = await files.fetchManifest(SERVER_URL);
  if (pack.maintenance?.enabled && !allowMaintenance) throw expectedError(pack.maintenance.message || 'Le serveur est en maintenance.');
  return pack;
}

// INSTALLER: first download of everything (no Microsoft account needed for that).
ipcMain.handle('install', async () => {
  if (playing) return;
  playing = true;
  control.begin(); // the Pause and Annuler buttons of the installation panel
  try {
    await prepare(await loadPackForGame());
    win.webContents.send('status', { step: 'done', text: 'Installation terminée!', progress: 1 });
  } catch (err) {
    reportError('install', err);
    throw err;
  } finally {
    control.end();
    playing = false;
  }
});

ipcMain.handle('install-control', (_event, action) => {
  if (action === 'pause') control.pause();
  if (action === 'resume') control.resume();
  if (action === 'cancel') control.cancel();
});
control.onChange((state) => win?.webContents.send('install-control', state));

// JOUER: apply updates if any, log in, start NeoForge and join the server.
// { noServer: true } (developer section): same, but the game stays on its title screen.
ipcMain.handle('play', async (_event, options = {}) => {
  if (playing) return;
  playing = true;
  const noServer = Boolean(options?.noServer);
  const clickedAt = Date.now(); // "launch" event: time from JOUER to the game process start
  try {
    const settings = loadSettings();
    const pack = await loadPackForGame({ allowMaintenance: noServer });
    const { installed, gameDir } = await prepare(pack);

    status('Connexion au compte...', null);
    if (await checkLoggedOut()) throw expectedError('Ton compte a été déconnecté par un administrateur. Reconnecte-toi pour jouer.');
    const account = await auth.refresh(config.azureClientId);
    presence.report(SERVER_URL, account, 'play', VERSION);

    status('Lancement du jeu (le premier démarrage de NeoForge peut prendre quelques minutes)...', null);
    const server = !noServer && pack.autoConnect && pack.server;
    const child = minecraft.launch(ROOT, installed, { account, ramMb: settings.ramMb, server, gameDir });
    telemetry.track('launch', { prepMs: Date.now() - clickedAt, solo: noServer });
    // Stats tab of the admin website: deaths and advancements read in the game chat (only on this server)
    gamestats.watch(child, {
      name: account.name,
      serverHost: pack.server?.host,
      send: (report) => presence.reportStats(SERVER_URL, account, report),
      keepAlive: () => presence.keepAwake(SERVER_URL),
    });

    win.webContents.send('game-started');
    discordState.game = { startedAt: Date.now(), noServer: !server };
    updateDiscord();
    if (settings.hideOnLaunch) win.hide();
    else win.minimize();

    child.on('error', (err) => {
      telemetry.track('error', { code: 'game_java_start', message: err.message });
      finish(`Java n'a pas pu démarrer: ${err.message}`);
    });
    child.on('exit', (code) => {
      if (code !== 0) telemetry.track('error', { code: 'game_exit', message: `code ${code}` });
      finish(code === 0 ? null : `Le jeu s'est arrêté avec une erreur (code ${code}). Voir logs/launcher-latest.log`);
    });
  } catch (err) {
    playing = false;
    reportError('play', err);
    throw err;
  }
});


function finish(error) {
  playing = false;
  discordState.game = null;
  updateDiscord();
  if (!win) return;
  win.show();
  win.restore();
  win.webContents.send('game-closed', error);
}

ipcMain.on('window', (_event, action) => {
  if (action === 'minimize') win.minimize();
  if (action === 'maximize') win.isMaximized() ? win.unmaximize() : win.maximize();
  if (action === 'close') win.close();
});

// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Startup update window (like Discord): check GitHub, update, then open the launcher
// ---------------------------------------------------------------------------

function createUpdateWindow() {
  const splash = new BrowserWindow({
    width: 380,
    height: 440,
    frame: false,
    resizable: false,
    backgroundColor: '#0f1117',
    show: false,
    webPreferences: { preload: path.join(__dirname, '..', 'updater-preload.js'), contextIsolation: true, sandbox: true },
  });
  splash.loadFile(path.join(__dirname, '..', 'renderer', 'updater.html'));
  splash.once('ready-to-show', () => splash.show());
  return splash;
}

const withTimeout = (promise, ms) =>
  Promise.race([promise, new Promise((_, reject) => setTimeout(() => reject(new Error('GitHub ne répond pas')), ms))]);

/**
 * Returns true when the launcher is restarting (or the installer took over), { handoff, splash } when the update
 * found is a Rust-era release that this pre-2.0 launcher migrates to directly (bridge.js, one open), else false.
 */
async function startupUpdate() {
  if (!app.isPackaged && !process.env.ATM_FORCE_UPDATER) return false; // "npm start": no updates
  const splash = createUpdateWindow();
  await new Promise((resolve) => splash.webContents.once('did-finish-load', resolve));
  const send = (state) => !splash.isDestroyed() && splash.webContents.send('updater-state', { current: VERSION, ...state });
  send({ phase: 'checking' });

  try {
    const settings = loadSettings();
    let beta = settings.beta.enabled && Boolean(settings.beta.key);
    if (beta) beta = await checkBetaKey(settings.beta.key).catch(() => true); // website down: keep the player's choice

    // Leaving the beta: the latest official version, even if it's older than this one (asked once).
    const leaving = Boolean(settings.reinstallOfficial);
    if (leaving) {
      saveSettings({ reinstallOfficial: false });
      beta = false;
    }
    const found = await withTimeout(updater.checkForUpdates({ repo: config.updateRepo, current: VERSION, beta, force: legacy.isOldApp() || leaving }), 10_000);
    let target = null;
    if (found.beta && updater.versionOf(found.beta) !== settings.declinedBeta) {
      send({ phase: 'beta-available', version: updater.versionOf(found.beta), label: updater.labelOf(found.beta) });
      const choice = await new Promise((resolve) => ipcMain.once('updater-choice', (_event, value) => resolve(value)));
      if (choice === 'beta') target = found.beta;
      else saveSettings({ declinedBeta: updater.versionOf(found.beta) });
    }
    if (!target) target = found.official;

    // One-open migration: rather than installing the Electron files of a 2.x release (then migrating at the next
    // start), the bridge installs the Rust launcher now, in this same window. Only for a release the updater would
    // install anyway (official, or the beta the player accepted): an official player never gets a beta.
    const handoff = bridge.handoffTarget({
      version: VERSION,
      target,
      releases: found.releases,
      platform: process.platform,
      declinedBeta: loadSettings().declinedBeta,
    });
    if (handoff) {
      const check = bridge.shouldMigrate({
        platform: process.platform,
        isPackaged: app.isPackaged,
        version: VERSION,
        target: updater.versionOf(handoff),
        env: process.env,
        settings: loadSettings(),
        isOldApp: legacy.isOldApp(),
      });
      // When it can't migrate now (failed less than an hour ago, ...), the normal update below installs the 2.x
      // Electron files, whose bridge tries again later: the existing safety net.
      if (check.ok) return { handoff, splash };
      console.log(`Passage direct au nouveau launcher ignoré: ${check.reason}`);
    }

    if (!target) {
      splash.close();
      return false;
    }

    const label = updater.labelOf(target); // "v1.0.0 - Sweet Minecraft Treat"
    const result = await updater.installUpdate(target, (state) => send({ ...state, label }));
    send({ phase: 'restarting', version: updater.versionOf(target), label });
    await new Promise((resolve) => setTimeout(resolve, 800));
    if (result === 'restart') app.relaunch();
    app.exit(0);
    return true;
  } catch (err) {
    console.warn(`Mise à jour impossible: ${err.message}`);
    send({ phase: 'error', message: err.message });
    await new Promise((resolve) => setTimeout(resolve, 2500));
    if (!splash.isDestroyed()) splash.close();
    return false;
  }
}

let startingUp = true; // the update window closes before the launcher window opens: don't quit then
app.whenReady().then(async () => {
  readyAt = Date.now();
  telemetry.configure({ serverUrl: SERVER_URL, version: VERSION, loadSettings, saveSettings, getPlayer: () => auth.loadAccount()?.name || null });
  const update = await startupUpdate();
  if (update === true) return;
  // From 2.0.0 the launcher is a Rust program: this Electron copy replaces itself with it (bridge.js), from a 2.x
  // Electron (same release) or directly from 1.5.1 (update.handoff, in the startup update window).
  // On any failure it carries on as before and tries again at a later start.
  const handoff = update?.handoff || null;
  const splash = update?.splash || null;
  const migrated = loadSettings().stayOnElectron ? false : await bridge
    .maybeMigrate({ version: VERSION, repo: config.updateRepo, loadSettings, saveSettings, createWindow: createUpdateWindow, release: handoff, window: splash, telemetry })
    .catch((err) => {
      console.warn(`Passage au nouveau launcher impossible: ${err.message}`);
      return false;
    });
  if (splash && !splash.isDestroyed()) splash.close();
  if (migrated) return;
  createWindow();
  startingUp = false;
  // First 5 minutes after opening (the startup already installed what was out), then every 8 minutes.
  setTimeout(() => {
    lookForLauncherUpdate();
    setInterval(lookForLauncherUpdate, 8 * 60_000);
  }, 5 * 60_000);
});
app.on('before-quit', () => discord.stop());
app.on('window-all-closed', () => {
  if (!startingUp) app.quit();
});
