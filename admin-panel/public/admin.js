// Admin website logic. Talks to admin-panel/server.js through /api/...
const $ = (id) => document.getElementById(id);

let pack = null;
let files = [];
let plugins = [];
let features = {};
let serverStatus = null;
let me = { name: '', owner: false, permissions: [] }; // the logged-in account
let permissionNames = {}; // permission -> label, from the server
const can = (permission) => me.permissions.includes(permission);

// ---------- Helpers ----------

async function api(method, url, body, isFile = false) {
  const res = await fetch(url, {
    method,
    headers: isFile ? { 'X-Admin': '1' } : { 'Content-Type': 'application/json', 'X-Admin': '1' },
    body: isFile ? body : body && JSON.stringify(body),
  });
  const data = await res.json().catch(() => ({}));
  if (res.status === 401 && url !== '/api/login') showLogin();
  if (!res.ok) throw Object.assign(new Error(data.error || `Erreur ${res.status}`), { status: res.status });
  return data;
}

const SVG_NS = 'http://www.w3.org/2000/svg';
function icon(name, className = 'ic') {
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('class', className);
  svg.setAttribute('aria-hidden', 'true');
  const use = document.createElementNS(SVG_NS, 'use');
  use.setAttribute('href', `#i-${name}`);
  svg.append(use);
  return svg;
}

// Toasts stack up (newest at the bottom), errors stay a bit longer, each can be closed.
// kind: false = success, true = error, 'warn' = done but with a caveat (amber, not an error).
function toast(message, kind = false) {
  const isError = kind === true;
  const isWarn = kind === 'warn';
  const close = el('button', { type: 'button', ariaLabel: 'Fermer' }, [icon('close')]);
  const node = el('div', { className: `toast${isError ? ' error-toast' : isWarn ? ' warn-toast' : ''}`, role: isError ? 'alert' : 'status' }, [
    icon(isError || isWarn ? 'alert' : 'check'),
    el('span', { textContent: message }),
    close,
  ]);
  const remove = () => {
    node.classList.add('leaving');
    setTimeout(() => node.remove(), 220);
  };
  close.onclick = remove;
  const list = $('toasts');
  list.append(node);
  while (list.children.length > 4) list.firstElementChild.remove();
  setTimeout(remove, isError || isWarn ? 7000 : 3800);
}

function formatSize(bytes) {
  if (bytes < 1024) return `${bytes} o`;
  if (bytes < 1024 ** 2) return `${(bytes / 1024).toFixed(1)} Ko`;
  if (bytes < 1024 ** 3) return `${(bytes / 1024 ** 2).toFixed(1)} Mo`;
  return `${(bytes / 1024 ** 3).toFixed(2)} Go`;
}

function el(tag, props = {}, children = []) {
  const { dataset, role, ariaLabel, ...rest } = props;
  const node = Object.assign(document.createElement(tag), rest);
  if (dataset) Object.assign(node.dataset, dataset);
  if (role) node.setAttribute('role', role);
  if (ariaLabel) node.setAttribute('aria-label', ariaLabel);
  // Buttons (and file labels) styled as buttons get the shared .btn look.
  if ((tag === 'button' || tag === 'label') && /\b(primary|ghost|danger)\b/.test(node.className) && !node.classList.contains('btn')) {
    node.classList.add('btn');
  }
  if (tag === 'button' && !props.type) node.type = 'button';
  node.append(...children);
  return node;
}

// Shows a spinner in a button while an action runs, and blocks double clicks.
async function busy(button, action) {
  if (!button || button.classList.contains('is-busy')) return action();
  button.classList.add('is-busy');
  button.setAttribute('aria-busy', 'true');
  try {
    return await action();
  } finally {
    button.classList.remove('is-busy');
    button.removeAttribute('aria-busy');
  }
}

// ---------- Confirm / prompt dialog (replaces confirm() and prompt()) ----------

/**
 * ask({ title, message, confirm, danger, fields: [{ name, label, type, value, placeholder, minlength }] })
 * -> without fields: true / false. With fields: { name: value } or null when cancelled.
 */
function ask({ title, message = '', confirm = 'Confirmer', danger = false, fields = null }) {
  const dialog = $('ask-dialog');
  $('ask-title').textContent = title;
  $('ask-message').textContent = message;
  $('ask-message').hidden = !message;
  $('ask-ok').textContent = confirm;
  $('ask-ok').className = `btn ${danger ? 'danger-solid' : 'primary'}`;
  $('ask-icon').className = `ask-icon${danger ? ' danger' : ''}`;
  $('ask-icon').replaceChildren(icon(danger ? 'alert' : fields ? 'info' : 'info'));
  $('ask-error').hidden = true;
  const inputs = (fields || []).map((f) =>
    el('input', {
      name: f.name,
      type: f.type || 'text',
      value: f.value || '',
      placeholder: f.placeholder || '',
      autocomplete: f.type === 'password' ? (f.name === 'current' ? 'current-password' : 'new-password') : 'off',
      autocapitalize: 'off',
      spellcheck: false,
    }),
  );
  $('ask-fields').replaceChildren(
    ...(fields || []).map((f, i) => el('label', { className: 'field' }, [el('span', { textContent: f.label }), inputs[i]])),
  );
  $('ask-fields').hidden = !fields;
  return new Promise((resolve) => {
    let done = false;
    const finish = (value) => {
      if (done) return;
      done = true;
      $('ask-form').onsubmit = null;
      $('ask-cancel').onclick = null;
      dialog.onclose = null;
      if (dialog.open) dialog.close();
      resolve(value);
    };
    $('ask-form').onsubmit = (event) => {
      event.preventDefault();
      if (!fields) return finish(true);
      for (const [i, f] of fields.entries()) {
        const value = inputs[i].value;
        if (f.required !== false && !value.trim()) {
          $('ask-error').textContent = `${f.label} : obligatoire.`;
          $('ask-error').hidden = false;
          return inputs[i].focus();
        }
        if (f.minlength && value.length < f.minlength) {
          $('ask-error').textContent = `${f.label} : ${f.minlength} caractères minimum.`;
          $('ask-error').hidden = false;
          return inputs[i].focus();
        }
      }
      finish(Object.fromEntries(fields.map((f, i) => [f.name, inputs[i].value])));
    };
    $('ask-cancel').onclick = () => finish(fields ? null : false);
    dialog.onclose = () => finish(fields ? null : false); // Escape key
    dialog.showModal();
    (inputs[0] || (danger ? $('ask-cancel') : $('ask-ok'))).focus();
  });
}

// ---------- Tab states (loading / error with retry) ----------

function tabLoading(name, loading) {
  $(`tab-${name}`)?.classList.toggle('is-loading', loading);
}

function tabError(name, err, retry) {
  const tab = $(`tab-${name}`);
  if (!tab) return;
  tab.querySelector('.tab-error')?.remove();
  if (!err) return;
  const box = el('div', { className: 'callout bad tab-error', role: 'alert' }, [
    el('span', { textContent: `Impossible de charger : ${err.message}` }),
    el('button', { className: 'ghost small', textContent: 'Réessayer', onclick: retry }),
  ]);
  tab.querySelector('.page-head').after(box);
}

// Loads a tab's data: spinner in its title while it runs, an error box with "Réessayer" if it fails.
async function loadTab(name, loader) {
  tabLoading(name, true);
  try {
    await loader();
    tabError(name, null);
  } catch (err) {
    tabError(name, err, () => loadTab(name, loader));
  } finally {
    tabLoading(name, false);
  }
}

// Tables become cards on phones: each cell gets its column name (from the table's header) as a label.
function labelTable(tbody) {
  const head = tbody.parentElement?.tHead;
  if (!head) return;
  const labels = [...head.rows[0].cells].map((th) => th.textContent.trim());
  for (const row of tbody.rows) [...row.cells].forEach((td, i) => labels[i] && (td.dataset.label = labels[i]));
}
const tableObserver = new MutationObserver((records) => {
  for (const record of records) if (record.target.tagName === 'TBODY') labelTable(record.target);
});
document.querySelectorAll('table tbody').forEach((tbody) => tableObserver.observe(tbody, { childList: true }));

// ---------- Views ----------

function showLogin() {
  $('app-view').hidden = true;
  $('login-view').hidden = false;
  ($('username').value ? $('password') : $('username')).focus();
}

async function showApp() {
  const state = await api('GET', '/api/state');
  ({ pack, files, plugins, features, me } = state);
  permissionNames = state.permissions;
  features.checking = features.agent; // what the server agent can do arrives a bit later (loadAgent)
  $('login-view').hidden = true;
  $('app-view').hidden = false;
  applyPermissions();
  render();
  refreshStatus();
  loadAgent();
  // Open the tab from the address (#launcher...) if this account can see it.
  const fromHash = location.hash.slice(1);
  const target = document.querySelector(`.nav[data-tab="${CSS.escape(fromHash)}"]`);
  if (target && !target.hidden) target.click();
  if (can('gallery')) refreshGalleryCount();
}

// The server agent runs on the Minecraft PC: asking it can take a few seconds, so the menu doesn't wait for it.
async function loadAgent() {
  if (!features.agent) return;
  try {
    const result = await api('GET', '/api/agent');
    features = result.features;
    plugins = result.plugins;
  } catch (err) {
    features = { ...features, checking: false, error: err.message };
  }
  render();
  // A tab opened while the agent was being checked: load what it needed now.
  const active = document.querySelector('.nav.active')?.dataset.tab;
  if (active === 'editor' || active === 'modpack') document.querySelector('.nav.active').click();
}

// Only the tabs and buttons this account is allowed to use.
function applyPermissions() {
  $('me-name').textContent = me.name;
  $('me-avatar').textContent = (me.name || '?').slice(0, 1);
  $('btn-my-password').hidden = me.owner;
  document.querySelectorAll('.nav[data-perm]').forEach((button) => (button.hidden = !can(button.dataset.perm)));
  // A group title without any visible tab is hidden too.
  document.querySelectorAll('.nav-group').forEach((title) => {
    let next = title.nextElementSibling;
    let any = false;
    while (next && !next.classList.contains('nav-group')) {
      if (!next.hidden) any = true;
      next = next.nextElementSibling;
    }
    title.hidden = !any;
  });
  document.querySelectorAll('.bnav[data-go]').forEach((button) => {
    const nav = document.querySelector(`.nav[data-tab="${button.dataset.go}"]`);
    if (nav) button.hidden = nav.hidden;
  });
  $('maintenance-card').hidden = !can('maintenance');
  $('live-card').hidden = !can('live');
  $('themes-card').hidden = !can('themes');
  const active = document.querySelector('.nav.active');
  if (active?.hidden) document.querySelector('.nav[data-tab="dashboard"]').click();
}

function render() {
  renderDashboard();
  renderServerForm();
  renderPlugins();
  renderNews();
  renderFiles();
  $('agent-error').hidden = !features.error && !features.checking;
  $('agent-error').textContent = features.checking
    ? 'Connexion à l\'agent du serveur...'
    : features.error ? `Agent du serveur : ${features.error}` : '';
  applyServerType();
  $('console-off').hidden = features.rcon;
  $('console-on').hidden = !features.rcon;
  $('maintenance-rcon').hidden = !features.rcon;
  renderModpack();
  $('editor-off').hidden = features.plugins;
  $('editor-on').hidden = !features.plugins;
  $('editor-github').hidden = !features.github;
  $('btn-merge').hidden = !features.github || !can('launcher');
}

// Live server status (players, version), refreshed every 10 seconds.
async function refreshStatus() {
  if ($('app-view').hidden) return;
  serverStatus = await api('GET', '/api/status').catch(() => null);
  renderDashboard();
}
setInterval(refreshStatus, 10000);

function renderDashboard() {
  const maintenance = pack.maintenance?.enabled;
  const online = serverStatus?.online;
  $('stat-status').textContent = maintenance ? 'Maintenance' : online ? 'En ligne' : serverStatus ? 'Hors ligne' : '...';
  $('stat-status').className = maintenance ? 'status-maintenance' : online ? 'status-online' : 'status-offline';
  $('topbar-status').className = `topbar-status ${maintenance ? 'maintenance' : online ? 'online' : serverStatus ? 'offline' : ''}`;
  $('topbar-status').title = $('stat-status').textContent;
  $('stat-players').textContent = online ? `${serverStatus.players.online} / ${serverStatus.players.max}` : '-';
  $('stat-version').textContent = online ? serverStatus.version : '-';
  $('stat-plugins').textContent = features.plugins ? String(plugins.filter((p) => p.enabled).length) : '-';
  const names = online ? serverStatus.players.list : [];
  $('players-card').hidden = names.length === 0;
  // Why it's offline + the address actually tried (helps with playit.gg ports).
  const offline = serverStatus && !online;
  $('offline-reason').hidden = !offline;
  if (offline) {
    $('offline-reason').textContent = serverStatus.reason
      ? `Hors ligne : ${serverStatus.reason}. Adresse testée : ${serverStatus.tried}.`
      : 'Hors ligne : aucune adresse de serveur dans l\'onglet Serveur.';
  }
  $('players-list').replaceChildren(...names.map((n) => el('span', { textContent: n })));
  // Don't overwrite what the admin is typing in the cards (the status refreshes every 10 seconds).
  const editing = (card) => card.contains(document.activeElement) && document.activeElement.tagName !== 'BUTTON';
  if (!editing($('maintenance-card'))) {
    $('maintenance-enabled').checked = Boolean(maintenance);
    $('maintenance-message').value = pack.maintenance?.message || '';
  }
  $('maintenance-card').classList.toggle('on', Boolean(maintenance));
  if (!editing($('live-card'))) {
    $('live-enabled').checked = Boolean(pack.live?.enabled);
    $('live-kind').value = pack.live?.kind === 'live' || !pack.live?.kind ? 'live' : 'record';
    $('live-by').value = pack.live?.by || '';
    $('live-message').value = pack.live?.message || '';
  }
  $('live-by').placeholder = me.name; // empty: the account that turns it on
  $('live-card').classList.toggle('on', Boolean(pack.live?.enabled));
  if (can('themes')) renderThemes();
}

function renderServerForm() {
  const form = $('server-form');
  form.packName.value = pack.name || '';
  form.season.value = pack.season || 'Saison 3';
  form.host.value = pack.server?.host || '';
  form.port.value = pack.server?.port || 25565;
  form.versionId.value = pack.versionId || '';
  form.version.value = pack.version || '';
  form.autoConnect.checked = Boolean(pack.autoConnect);
  form.betaKey.value = '';
  form.betaKey.placeholder = pack.betaKeySet
    ? 'Une clé est active (cachée). Tape ou génère une nouvelle clé pour la remplacer.'
    : 'Aucune clé : la bêta est désactivée pour tout le monde';
  $('btn-del-beta').hidden = !pack.betaKeySet;
}

function newsItem(item = {}) {
  // New news: written by the logged-in account. Existing ones keep their author.
  const author = item.id ? item.author || 'inconnu' : me.name;
  const title = el('input', { className: 'news-title', placeholder: 'Titre', value: item.title || '', ariaLabel: 'Titre' });
  const card = el('div', { className: `card news-item${item.id ? '' : ' is-new'}` }, [
    el('div', { className: 'news-head' }, [
      el('span', { className: 'news-author muted small', textContent: `${item.id ? '' : 'Nouvelle · '}Auteur : ${author}` }),
      el('button', {
        className: 'danger small',
        textContent: 'Supprimer',
        onclick: async () => {
          const ok = await ask({
            title: 'Supprimer cette nouvelle ?',
            message: `« ${title.value || 'Sans titre'} » sera retirée du launcher quand tu cliqueras « Publier ».`,
            confirm: 'Supprimer',
            danger: true,
          });
          if (!ok) return;
          card.remove();
          updateNewsEmpty();
          toast('Nouvelle retirée · clique « Publier » pour l\'appliquer');
        },
      }),
    ]),
    title,
    el('input', { className: 'news-date', type: 'date', value: item.date || new Date().toISOString().slice(0, 10), ariaLabel: 'Date' }),
    el('textarea', { className: 'news-body', placeholder: 'Texte de la nouvelle', value: item.body || '', ariaLabel: 'Texte' }),
    el('input', { className: 'news-url', placeholder: 'Lien (facultatif) https://...', value: item.url || '', ariaLabel: 'Lien', inputMode: 'url' }),
  ]);
  card.dataset.id = item.id || '';
  return card;
}

const updateNewsEmpty = () => ($('news-empty').hidden = $('news-editor').children.length > 0);

function renderNews() {
  $('news-editor').replaceChildren(...(pack.news || []).map(newsItem));
  updateNewsEmpty();
}

function renderPlugins() {
  $('plugins-off').hidden = features.plugins;
  $('plugins-on').hidden = !features.plugins;
  const sorted = [...plugins].sort((a, b) => a.name.localeCompare(b.name));
  $('plugins-empty').hidden = sorted.length > 0;
  $('plugin-list').replaceChildren(
    ...sorted.map((p) =>
      el('tr', {}, [
        el('td', { textContent: p.name.replace(/\.disabled$/, '') }),
        el('td', { textContent: formatSize(p.size) }),
        el('td', {}, [el('span', { className: `badge ${p.enabled ? 'on' : 'off'}`, textContent: p.enabled ? 'Activé' : 'Désactivé' })]),
        el('td', {}, [
          el('button', { className: 'ghost small', textContent: p.enabled ? 'Désactiver' : 'Activer', onclick: (e) => busy(e.currentTarget, () => togglePlugin(p.name)) }),
          el('button', { className: 'danger small', textContent: 'Supprimer', onclick: () => deletePlugin(p.name) }),
        ]),
      ]),
    ),
  );
}

function renderFiles() {
  const filter = $('file-filter').value.toLowerCase();
  const shown = files.filter((f) => f.path.toLowerCase().includes(filter)).sort((a, b) => a.path.localeCompare(b.path));
  $('file-summary').textContent = `${shown.length} fichier(s)`;
  $('files-empty').hidden = shown.length > 0;
  $('files-empty').textContent = files.length ? 'Aucun fichier ne correspond à la recherche.' : 'Aucun fichier pour l\'instant.';
  $('file-list').replaceChildren(
    ...shown.map((f) =>
      el('tr', {}, [
        el('td', { className: 'mono', textContent: f.path }),
        el('td', { textContent: formatSize(f.size) }),
        el('td', {}, [el('button', { className: 'danger small', textContent: 'Supprimer', onclick: () => deleteFile(f.path) })]),
      ]),
    ),
  );
}

// ---------- Navigation (sidebar on computers, bottom bar + drawer on phones) ----------

function openDrawer(open) {
  $('sidebar').classList.toggle('open', open);
  $('scrim').hidden = !open;
  $('btn-drawer').setAttribute('aria-expanded', String(open));
  document.body.style.overflow = open ? 'hidden' : '';
  if (open) $('sidebar').querySelector('.nav.active, .nav:not([hidden])')?.focus();
}
$('btn-drawer').onclick = () => openDrawer(true);
$('btn-drawer-close').onclick = () => openDrawer(false);
$('scrim').onclick = () => openDrawer(false);
document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && $('sidebar').classList.contains('open')) openDrawer(false);
});
document.querySelectorAll('.bnav').forEach((button) => {
  button.onclick = () => {
    if (button.dataset.go === 'menu') return openDrawer(true);
    document.querySelector(`.nav[data-tab="${button.dataset.go}"]`)?.click();
  };
});

// Back / forward or a link to #tab: open that tab.
window.addEventListener('hashchange', () => {
  if ($('app-view').hidden) return;
  const target = document.querySelector(`.nav[data-tab="${CSS.escape(location.hash.slice(1) || 'dashboard')}"]`);
  if (target && !target.hidden && !target.classList.contains('active')) target.click();
});

// ---------- Actions ----------

$('login-form').onsubmit = async (event) => {
  event.preventDefault();
  $('login-error').hidden = true;
  if (!$('password').value) {
    $('login-error').textContent = 'Entre ton mot de passe.';
    $('login-error').hidden = false;
    return $('password').focus();
  }
  await busy($('btn-login'), async () => {
    try {
      await api('POST', '/api/login', { username: $('username').value.trim(), password: $('password').value });
      $('password').value = '';
      await showApp();
    } catch (err) {
      $('login-error').textContent = err.message;
      $('login-error').hidden = false;
    }
  });
};

$('btn-logout').onclick = async () => {
  await api('POST', '/api/logout').catch(() => {});
  openDrawer(false);
  showLogin();
};

document.querySelectorAll('.nav').forEach((button) => {
  button.onclick = () => {
    const tab = button.dataset.tab;
    document.querySelectorAll('.nav').forEach((b) => {
      b.classList.toggle('active', b === button);
      if (b === button) b.setAttribute('aria-current', 'page');
      else b.removeAttribute('aria-current');
    });
    document.querySelectorAll('.bnav').forEach((b) => b.classList.toggle('active', b.dataset.go === tab));
    document.querySelectorAll('.tab').forEach((section) => (section.hidden = section.id !== `tab-${tab}`));
    $('topbar-title').textContent = button.querySelector('span').textContent;
    if (location.hash.slice(1) !== tab) history.replaceState(null, '', tab === 'dashboard' ? location.pathname : `#${tab}`);
    if ($('sidebar').classList.contains('open')) openDrawer(false);
    window.scrollTo({ top: 0 });
    if (tab === 'players') loadPlayers();
    if (tab === 'stats') loadStats();
    if (tab === 'accounts') loadAccounts();
    if (tab === 'gallery') loadGallery();
    if (tab === 'launcher') loadLauncherStats();
    if (tab === 'modpack') {
      loadEditor();
      if (features.modpack) followPublish();
      loadGithubVersions();
    }
    if (tab === 'editor' && !editor.loaded && features.plugins) {
      editor.loaded = true;
      openDir('');
      refreshPending();
    }
  };
});

$('btn-maintenance').onclick = (event) =>
  busy(event.currentTarget, async () => {
    try {
      let warning;
      ({ pack, warning } = await api('PUT', '/api/maintenance', {
        enabled: $('maintenance-enabled').checked,
        message: $('maintenance-message').value,
      }));
      document.activeElement?.blur();
      renderDashboard();
      toast(pack.maintenance.enabled ? 'Mode maintenance activé' : 'Serveur de nouveau ouvert');
      if (warning) toast(warning, true);
    } catch (err) {
      toast(err.message, true);
    }
  });

$('btn-live').onclick = (event) =>
  busy(event.currentTarget, async () => {
    try {
      let warning;
      ({ pack, warning } = await api('PUT', '/api/live', {
        enabled: $('live-enabled').checked,
        kind: $('live-kind').value,
        by: $('live-by').value,
        message: $('live-message').value,
      }));
      document.activeElement?.blur();
      renderDashboard();
      toast(pack.live.enabled ? 'Activé' : 'Désactivé');
      if (warning) toast(warning, true);
    } catch (err) {
      toast(err.message, true);
    }
  });

// ---------- Special themes (seasonal effects of the launchers, see admin-panel/themes.js) ----------

// Same order and defaults as the server; priority = the theme a launcher shows when several are on.
const THEMES = [
  { key: 'winter', label: 'Hiver', emoji: '❄️', description: 'Aurores, neige qui s\'accumule, givre et bouton JOUER glacé.', default: true },
  { key: 'christmas', label: 'Noël', emoji: '🎄', description: 'Neige douce, guirlande lumineuse en haut et étoiles dorées.', default: false },
  { key: 'easter', label: 'Pâques', emoji: '🐣', description: 'Couleurs pastel, confettis qui flottent et petits œufs décorés.', default: false },
  { key: 'spring', label: 'Printemps', emoji: '🌸', description: 'Pétales de cerisier qui tombent en tournoyant.', default: false },
  { key: 'summer', label: 'Été', emoji: '☀️', description: 'Soleil chaud, rayons de lumière et lucioles.', default: false },
  { key: 'fall', label: 'Automne', emoji: '🍁', description: 'Feuilles d\'érable emportées par le vent.', default: false },
  { key: 'halloween', label: 'Halloween', emoji: '🎃', description: 'Chauves-souris, brume violette et orange, lueur de la lune.', default: false },
];
const THEME_PRIORITY = ['halloween', 'christmas', 'easter', 'winter', 'fall', 'summer', 'spring'];
const themeState = () => Object.fromEntries(THEMES.map((t) => [t.key, typeof pack.themes?.[t.key] === 'boolean' ? pack.themes[t.key] : t.default]));
let themeQueue = Promise.resolve(); // one save at a time, so answers can't arrive out of order

function buildThemeList() {
  $('theme-list').replaceChildren(
    ...THEMES.map((theme) => {
      const id = `theme-${theme.key}`;
      const input = el('input', { type: 'checkbox', id, role: 'switch' });
      // name = the title only (the description is read once, as the description)
      input.setAttribute('aria-labelledby', `${id}-name`);
      input.setAttribute('aria-describedby', `${id}-desc`);
      input.dataset.theme = theme.key;
      // While a save runs the switch stays enabled (disabling it would drop the keyboard focus); clicks are ignored.
      input.onclick = (event) => {
        if (input.closest('.theme-item').classList.contains('is-saving')) event.preventDefault();
      };
      input.onchange = () => saveTheme(theme, input);
      return el('li', { className: 'theme-item', dataset: { theme: theme.key } }, [
        el('span', { className: 'theme-emoji', textContent: theme.emoji }),
        el('label', { className: 'theme-text', htmlFor: id }, [
          el('strong', { id: `${id}-name`, textContent: theme.label }),
          el('span', { className: 'theme-desc', id: `${id}-desc`, textContent: theme.description }),
        ]),
        el('span', { className: 'theme-spinner' }),
        el('span', { className: 'switch' }, [input, el('span')]),
      ]);
    }),
  );
  $('theme-list').querySelectorAll('.theme-emoji, .theme-spinner, .switch > span').forEach((node) => node.setAttribute('aria-hidden', 'true'));
}

function renderThemes() {
  if (!$('theme-list').children.length) buildThemeList();
  const state = themeState();
  for (const input of $('theme-list').querySelectorAll('input[data-theme]')) {
    const item = input.closest('.theme-item');
    if (item.classList.contains('is-saving')) continue; // the switch already shows what is being saved
    input.checked = state[input.dataset.theme];
    item.classList.toggle('on', input.checked);
  }
  const shown = THEME_PRIORITY.find((key) => state[key]);
  const count = THEMES.filter((t) => state[t.key]).length;
  const badge = $('themes-active');
  badge.className = `badge ${shown ? 'on' : 'off'}`;
  badge.textContent = shown
    ? `${count > 1 ? `${count} activés · affiché : ` : 'Activé : '}${THEMES.find((t) => t.key === shown).label}`
    : 'Aucun thème';
}

function saveTheme(theme, input) {
  const enabled = input.checked;
  const item = input.closest('.theme-item');
  item.classList.add('is-saving');
  item.classList.toggle('on', enabled);
  input.setAttribute('aria-busy', 'true');
  themeQueue = themeQueue.then(async () => {
    try {
      ({ pack } = await api('PUT', '/api/themes', { key: theme.key, enabled }));
      $('themes-error').hidden = true;
      toast(`Thème ${theme.label} ${enabled ? 'activé' : 'désactivé'}`);
    } catch (err) {
      input.checked = !enabled;
      const reason = err.status ? err.message : 'impossible de joindre le serveur, réessaie dans un instant';
      // the details stay in the card's callout; the toast only says it failed
      $('themes-error').textContent = `Le thème ${theme.label} n'a pas pu être ${enabled ? 'activé' : 'désactivé'} : ${reason}.`.replace(/\.\.$/, '.');
      $('themes-error').hidden = false;
      toast(`Thème ${theme.label} : échec de l'enregistrement`, true);
    } finally {
      item.classList.remove('is-saving');
      input.removeAttribute('aria-busy');
      renderThemes();
    }
  });
}

$('server-form').onsubmit = async (event) => {
  event.preventDefault();
  const form = event.target;
  const newBetaKey = form.betaKey.value.trim();
  await busy(form.querySelector('[type=submit]'), async () => {
    try {
      ({ pack } = await api('PUT', '/api/pack', {
        name: form.packName.value,
        season: form.season.value.trim() || 'Saison 3',
        version: form.version.value,
        versionId: form.versionId.value,
        autoConnect: form.autoConnect.checked,
        ...(newBetaKey ? { betaKey: newBetaKey } : {}),
        server: { host: form.host.value, port: form.port.value },
      }));
      render();
      toast(newBetaKey ? `Enregistré. Nouvelle clé bêta : ${newBetaKey} (copie-la, elle ne sera plus affichée)` : 'Informations du serveur enregistrées');
      if (newBetaKey) form.betaKey.value = newBetaKey; // still visible until the page is reloaded
    } catch (err) {
      toast(err.message, true);
    }
  });
};

$('btn-add-news').onclick = () => {
  const card = newsItem();
  $('news-editor').prepend(card);
  updateNewsEmpty();
  card.querySelector('.news-title').focus();
};

$('btn-save-news').onclick = (event) =>
  busy(event.currentTarget, async () => {
    const news = [...document.querySelectorAll('.news-item')].map((card) => ({
      id: card.dataset.id || undefined,
      title: card.querySelector('.news-title').value,
      date: card.querySelector('.news-date').value,
      body: card.querySelector('.news-body').value,
      url: card.querySelector('.news-url').value,
    }));
    try {
      ({ pack } = await api('PUT', '/api/news', { news }));
      renderNews(); // the new news now have their id and author
      toast('Nouvelles publiées');
    } catch (err) {
      toast(err.message, true);
    }
  });

async function uploadFiles(list) {
  const dir = $('upload-dir').value.trim().replace(/^\/+|\/+$/g, '');
  const progress = $('upload-progress');
  progress.hidden = false;
  try {
    for (const [i, file] of [...list].entries()) {
      progress.textContent = `Envoi ${i + 1}/${list.length} : ${file.name}...`;
      const target = dir ? `${dir}/${file.name}` : file.name;
      ({ pack, files } = await api('PUT', `/api/files?path=${encodeURIComponent(target)}`, file, true));
    }
    render();
    toast(`${list.length} fichier(s) ajouté(s) · version ${pack.version}`);
  } catch (err) {
    toast(err.message, true);
  } finally {
    progress.hidden = true;
    $('file-input').value = '';
  }
}

async function deleteFile(filePath) {
  const ok = await ask({ title: `Supprimer ${filePath} ?`, message: 'Il sera aussi retiré chez les joueurs.', confirm: 'Supprimer', danger: true });
  if (!ok) return;
  try {
    ({ pack, files } = await api('DELETE', `/api/files?path=${encodeURIComponent(filePath)}`));
    render();
    toast(`Fichier supprimé · version ${pack.version}`);
  } catch (err) {
    toast(err.message, true);
  }
}

// ---------- Server mods (NeoForge) or plugins (Paper) ----------

const isPaper = () => features.serverType === 'paper';
const addonWord = (n = 1) => (isPaper() ? 'plugin' : 'mod') + (n > 1 ? 's' : '');

// The agent says which server it manages: the website talks about mods (NeoForge) or plugins (Paper).
function applyServerType() {
  const paper = isPaper();
  $('nav-addons-label').textContent = paper ? 'Plugins' : 'Mods du serveur';
  if (document.querySelector('.nav.active') === $('nav-addons')) $('topbar-title').textContent = $('nav-addons-label').textContent;
  $('addons-title').textContent = paper ? 'Plugins' : 'Mods du serveur';
  $('stat-addons-label').textContent = paper ? 'Plugins actifs' : 'Mods du serveur';
  $('addons-column').textContent = paper ? 'Plugin' : 'Mod';
  $('addons-drop').textContent = paper ? 'Glisse un plugin (.jar) ici' : 'Glisse un mod (.jar) ici';
  $('addons-drop-hint').textContent = `ou touche pour choisir · un ${addonWord()} existant avec le même nom est remplacé (mise à jour)`;
  if (paper) $('addons-notice').textContent = 'Les changements de plugins s\'appliquent au prochain redémarrage du serveur Paper.';
  $('quick-plugins').hidden = !paper;
  $('quick-tps').dataset.cmd = paper ? 'tps' : 'neoforge tps';
}

async function uploadPlugins(list) {
  try {
    for (const file of list) {
      if (!file.name.endsWith('.jar')) throw new Error(`${file.name} n'est pas un fichier .jar`);
      ({ plugins } = await api('PUT', `/api/plugins?name=${encodeURIComponent(file.name)}`, file, true));
    }
    renderPlugins();
    renderDashboard();
    toast(`${list.length} ${addonWord(list.length)} installé(s) · redémarre le serveur pour les charger`);
  } catch (err) {
    toast(err.message, true);
  } finally {
    $('plugin-input').value = '';
  }
}

async function togglePlugin(name) {
  try {
    ({ plugins } = await api('POST', '/api/plugins/toggle', { name }));
    renderPlugins();
    renderDashboard();
    toast(name.endsWith('.disabled') ? 'Activé · redémarre le serveur' : 'Désactivé · redémarre le serveur');
  } catch (err) {
    toast(err.message, true);
  }
}

async function deletePlugin(name) {
  const ok = await ask({ title: `Supprimer ${name} du serveur ?`, message: 'Le fichier .jar est effacé du serveur. Redémarre le serveur ensuite.', confirm: 'Supprimer', danger: true });
  if (!ok) return;
  try {
    ({ plugins } = await api('DELETE', `/api/plugins?name=${encodeURIComponent(name)}`));
    renderPlugins();
    renderDashboard();
    toast('Supprimé · redémarre le serveur');
  } catch (err) {
    toast(err.message, true);
  }
}

$('plugin-input').onchange = (event) => uploadPlugins([...event.target.files]);
setupDropZone($('plugin-drop'), (list) => uploadPlugins([...list]));

// A random beta key that's easy to share: e.g. "QC-7F3K-9P2M-X4TB"
$('btn-del-beta').onclick = async () => {
  const ok = await ask({ title: 'Supprimer la clé bêta ?', message: 'Plus personne ne recevra les versions dev.', confirm: 'Supprimer la clé', danger: true });
  if (!ok) return;
  try {
    ({ pack } = await api('PUT', '/api/pack', { betaKey: null }));
    render();
    toast('Clé bêta supprimée');
  } catch (err) {
    toast(err.message, true);
  }
};

$('btn-gen-beta').onclick = () => {
  const chars = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789';
  const random = crypto.getRandomValues(new Uint8Array(12));
  const part = (from) => [...random.slice(from, from + 4)].map((n) => chars[n % chars.length]).join('');
  $('server-form').betaKey.value = `QC-${part(0)}-${part(4)}-${part(8)}`;
  toast('Clé générée : copie-la, puis clique « Enregistrer »');
};

$('btn-copy-beta').onclick = async () => {
  const value = $('server-form').betaKey.value.trim();
  if (!value) return toast('Aucune clé à copier : génère ou tape une clé d\'abord', true);
  try {
    await navigator.clipboard.writeText(value);
    toast('Clé copiée');
  } catch {
    $('server-form').betaKey.select();
    toast('Copie impossible ici : la clé est sélectionnée, copie-la à la main', true);
  }
};

// ---------- Modpack ----------

function renderModpack() {
  const mp = pack.modpack;
  $('modpack-current').replaceChildren(
    el('h2', { className: 'card-title', textContent: 'Version publiée' }),
    mp
      ? el('div', { className: 'modpack-facts' }, [
          el('div', {}, [el('strong', { textContent: mp.version }), el('span', { className: 'muted', textContent: 'Modpack' })]),
          el('div', {}, [el('strong', { textContent: mp.minecraft }), el('span', { className: 'muted', textContent: 'Minecraft' })]),
          el('div', {}, [el('strong', { textContent: mp.neoforge }), el('span', { className: 'muted', textContent: 'NeoForge' })]),
          el('div', {}, [
            el('strong', { textContent: `${mp.files} · ${formatSize(mp.size)}` }),
            el('span', { className: 'muted', textContent: 'Fichiers' }),
          ]),
        ])
      : el('p', { className: 'muted', textContent: "Aucun modpack publié : les launchers affichent « Le modpack n'est pas encore publié »." }),
  );
  // Hide / show / remove the active modpack
  if (mp) {
    $('modpack-current').append(
      el('div', { className: 'modpack-actions' }, [
        pack.modpackHidden
          ? el('span', { className: 'badge warn', textContent: 'Masqué : les joueurs ne le voient pas' })
          : el('span', { className: 'badge on', textContent: 'Visible par les joueurs' }),
        el('button', {
          className: 'ghost small',
          textContent: pack.modpackHidden ? 'Afficher aux joueurs' : 'Masquer aux joueurs',
          onclick: () => setModpackVisibility(!pack.modpackHidden),
        }),
        el('button', { className: 'danger small', textContent: 'Retirer le modpack', onclick: removeModpack }),
      ]),
    );
  }
  const form = $('modpack-form');
  $('modpack-off').hidden = Boolean(features.modpack);
  form.hidden = !features.modpack;
  if (mp && !form.neoforge.value) form.neoforge.value = mp.neoforge;
  if (mp && form.minecraft.value === '1.21.1') form.minecraft.value = mp.minecraft;
}

// Versions on GitHub (published from the server's PC or with publish-modpack.bat on another PC)
async function loadGithubVersions() {
  if (!features.github) return;
  try {
    const { versions, active } = await api('GET', '/api/modpack/github');
    $('modpack-github').hidden = versions.length === 0;
    $('modpack-versions').replaceChildren(
      ...versions.map((v) =>
        el('tr', {}, [
          el('td', { textContent: `Modpack ${v.version}` }),
          el('td', { className: 'muted', textContent: `NeoForge ${v.neoforge} · ${v.files} fichiers · ${formatSize(v.size)}` }),
          el('td', {}, [
            ...(v.manifestUrl === active
              ? [el('span', { className: 'badge on', textContent: 'Active' })]
              : [
                  el('button', { className: 'primary small', textContent: 'Activer', onclick: () => activateVersion(v) }),
                  el('button', { className: 'danger small', textContent: 'Supprimer', onclick: () => deleteVersion(v) }),
                ]),
          ]),
        ]),
      ),
    );
  } catch (err) {
    toast(err.message, true);
  }
}

async function setModpackVisibility(visible) {
  const ok = await ask(
    visible
      ? { title: 'Afficher le modpack ?', message: 'Les joueurs pourront de nouveau installer et jouer.', confirm: 'Afficher' }
      : {
          title: 'Masquer le modpack ?',
          message: "Les launchers afficheront qu'il n'est pas disponible et ne pourront plus installer ni jouer, jusqu'à ce que tu l'affiches de nouveau.",
          confirm: 'Masquer',
          danger: true,
        },
  );
  if (!ok) return;
  try {
    ({ pack } = await api('POST', '/api/modpack/visibility', { hidden: !visible }));
    renderModpack();
    toast(visible ? 'Modpack visible par les joueurs' : 'Modpack masqué');
  } catch (err) {
    toast(err.message, true);
  }
}

async function removeModpack() {
  const ok = await ask({
    title: 'Retirer le modpack actif ?',
    message: 'Les launchers afficheront « pas encore publié ». Ses fichiers restent sur GitHub : « Activer » dans la liste le remet.',
    confirm: 'Retirer',
    danger: true,
  });
  if (!ok) return;
  try {
    ({ pack } = await api('POST', '/api/modpack/remove'));
    renderModpack();
    loadGithubVersions();
    toast('Modpack retiré');
  } catch (err) {
    toast(err.message, true);
  }
}

async function deleteVersion(v) {
  const ok = await ask({ title: `Supprimer le modpack ${v.version} de GitHub ?`, message: 'Il ne pourra plus être activé.', confirm: 'Supprimer', danger: true });
  if (!ok) return;
  try {
    await api('POST', '/api/modpack/delete-version', { manifestUrl: v.manifestUrl });
    loadGithubVersions();
    toast(`Modpack ${v.version} supprimé`);
  } catch (err) {
    toast(err.message, true);
  }
}

async function activateVersion(v) {
  const ok = await ask({ title: `Activer le modpack ${v.version} ?`, message: "Les joueurs l'installeront au prochain JOUER.", confirm: 'Activer' });
  if (!ok) return;
  try {
    ({ modpack: pack.modpack } = await api('POST', '/api/modpack/activate', { manifestUrl: v.manifestUrl }));
    renderModpack();
    loadGithubVersions();
    toast(`Modpack ${v.version} activé`);
  } catch (err) {
    toast(err.message, true);
  }
}

let publishTimer = null;
let lastPublishState = null; // only announce the end of a publish we watched running
async function followPublish() {
  try {
    const { job, modpack } = await api('GET', '/api/modpack/status');
    const justFinished = lastPublishState === 'running' && job.state !== 'running';
    lastPublishState = job.state;
    $('publish-progress').hidden = job.state === 'idle';
    $('publish-step').textContent =
      job.state === 'error' ? `Échec : ${job.message}` : job.state === 'done' ? `Modpack ${job.result.version} publié!` : `${job.step}...`;
    $('publish-detail').textContent = job.total ? `${job.done} / ${job.total}` : '';
    $('publish-bar').style.width = job.state === 'done' ? '100%' : job.total ? `${(job.done / job.total) * 100}%` : '5%';
    $('btn-publish').disabled = job.state === 'running';
    if (job.state === 'running') {
      publishTimer = setTimeout(followPublish, 1500);
    } else if (job.state === 'done' && modpack) {
      pack.modpack = modpack;
      renderModpack();
      if (justFinished) toast(`Modpack ${modpack.version} publié : les joueurs l'auront au prochain JOUER`);
      if (justFinished) loadGithubVersions();
    } else if (job.state === 'error' && justFinished) {
      toast(job.message, true);
    }
  } catch (err) {
    toast(err.message, true);
    $('btn-publish').disabled = false;
  }
}

$('modpack-form').onsubmit = async (event) => {
  event.preventDefault();
  const form = event.target;
  try {
    clearTimeout(publishTimer);
    await api('POST', '/api/modpack/publish', {
      version: form.version.value.trim(),
      minecraft: form.minecraft.value.trim(),
      neoforge: form.neoforge.value.trim(),
    });
    followPublish();
  } catch (err) {
    toast(err.message, true);
  }
};

// ---------- Server file editor ----------

const editor = { loaded: false, dir: '', file: null, original: '' };
const isDirty = () => editor.file !== null && $('editor').value !== editor.original;

async function confirmDiscard() {
  return !isDirty() || ask({ title: 'Abandonner tes modifications ?', message: 'Tu as des modifications non enregistrées dans ce fichier.', confirm: 'Abandonner', danger: true });
}

function renderBreadcrumb() {
  const parts = editor.dir ? editor.dir.split('/') : [];
  const crumbs = [el('button', { textContent: 'serveur', onclick: () => openDir('') })];
  parts.forEach((part, i) => {
    crumbs.push(el('span', { className: 'muted', textContent: '/' }));
    crumbs.push(el('button', { textContent: part, onclick: () => openDir(parts.slice(0, i + 1).join('/')) }));
  });
  $('breadcrumb').replaceChildren(...crumbs);
}

async function openDir(dir) {
  try {
    const { entries } = await api('GET', `/api/server-files?dir=${encodeURIComponent(dir)}`);
    editor.dir = dir;
    renderBreadcrumb();
    const join = (name) => (dir ? `${dir}/${name}` : name);
    const items = [];
    if (dir) items.push(el('li', {}, [el('button', { textContent: '⬑ ..', onclick: () => openDir(dir.split('/').slice(0, -1).join('/')) })]));
    for (const entry of entries) {
      const full = join(entry.name);
      const button = entry.type === 'dir'
        ? el('button', { textContent: `📁 ${entry.name}`, onclick: () => openDir(full) })
        : el('button', {
            textContent: `📄 ${entry.name}`,
            title: entry.editable ? full : 'Ce type de fichier ne peut pas être modifié ici',
            disabled: !entry.editable,
            className: full === editor.file ? 'active' : '',
            onclick: () => openFile(full),
          });
      items.push(el('li', {}, [button]));
    }
    if (!entries.length) items.push(el('li', { className: 'muted', textContent: 'Dossier vide.' }));
    $('dir-list').replaceChildren(...items);
  } catch (err) {
    toast(err.message, true);
  }
}

async function openFile(filePath) {
  if (!(await confirmDiscard())) return;
  try {
    const { content } = await api('GET', `/api/server-file?path=${encodeURIComponent(filePath)}`);
    editor.file = filePath;
    editor.original = content;
    $('editor').value = content;
    $('editor').disabled = false;
    $('btn-save-file').disabled = false;
    $('editor-path').textContent = filePath;
    $('editor-status').textContent = '';
    document.querySelectorAll('#dir-list button').forEach((b) => b.classList.toggle('active', b.title === filePath));
    if (window.matchMedia('(max-width: 999px)').matches) $('editor').scrollIntoView({ block: 'start', behavior: 'smooth' });
  } catch (err) {
    toast(err.message, true);
  }
}

async function saveFile() {
  if (editor.file === null) return;
  const content = $('editor').value;
  $('btn-save-file').disabled = true;
  try {
    const result = await api('PUT', `/api/server-file?path=${encodeURIComponent(editor.file)}`, content, true);
    editor.original = content;
    $('editor-status').textContent = `Enregistré à ${new Date().toLocaleTimeString('fr-CA')}`;
    if (result.warning) toast(result.warning, 'warn');
    else toast('Enregistré sur le serveur + commit sur admin-website');
    refreshPending();
  } catch (err) {
    toast(err.message, true);
  } finally {
    $('btn-save-file').disabled = false;
  }
}

async function refreshPending() {
  if (!features.github || !can('launcher')) return;
  try {
    const { pending } = await api('GET', '/api/versions');
    $('pending-count').textContent = pending ? `${pending} modification(s) en attente de fusion.` : 'Aucune modification en attente.';
  } catch {
    $('pending-count').textContent = '';
  }
}

$('btn-save-file').onclick = saveFile;
$('editor').oninput = () => {
  $('editor-status').textContent = isDirty() ? 'Modifications non enregistrées' : '';
};
$('editor').onkeydown = (event) => {
  if ((event.ctrlKey || event.metaKey) && event.key === 's') {
    event.preventDefault();
    saveFile();
  } else if (event.key === 'Tab' && !event.shiftKey) {
    // Tab inserts spaces instead of leaving the editor (YAML doesn't allow tab characters). Shift+Tab leaves it.
    event.preventDefault();
    event.target.setRangeText('  ', event.target.selectionStart, event.target.selectionEnd, 'end');
  }
};
window.addEventListener('beforeunload', (event) => {
  if (isDirty()) event.preventDefault();
});

// ---------- Merge into main ----------

$('btn-merge').onclick = (event) =>
  busy(event.currentTarget, async () => {
    try {
      const { official, officialName, dev, pending } = await api('GET', '/api/versions');
      $('current-official').textContent = official ? `${official}${officialName ? ` - ${officialName}` : ''}` : 'aucune';
      $('merge-name').value = '';
      $('merge-name-hint').textContent = officialName
        ? `Vide : la nouvelle version garde le nom « ${officialName} ».`
        : 'Vide : la nouvelle version garde le nom actuel.';
      $('current-dev').textContent = dev || 'aucune';
      $('merge-pending').textContent = pending
        ? `${pending} modification(s) de la branche admin-website seront fusionnées dans main.`
        : 'Aucune modification en attente : enregistre un fichier d\'abord.';
      $('btn-merge-confirm').disabled = !pending;
      $('merge-error').hidden = true;
      $('merge-version').value = '';
      $('merge-dialog').showModal();
      $('merge-version').focus();
    } catch (err) {
      toast(err.message, true);
    }
  });

$('btn-merge-cancel').onclick = () => $('merge-dialog').close();

$('merge-form').onsubmit = async (event) => {
  event.preventDefault();
  const channel = event.target.channel.value;
  $('btn-merge-confirm').disabled = true;
  $('merge-error').hidden = true;
  try {
    const { number } = await api('POST', '/api/merge', { channel, version: $('merge-version').value, name: $('merge-name').value });
    $('merge-dialog').close();
    toast(`Pull request #${number} créée et fusionnée dans main`);
    refreshPending();
  } catch (err) {
    $('merge-error').textContent = err.message;
    $('merge-error').hidden = false;
  } finally {
    $('btn-merge-confirm').disabled = false;
  }
};

// ---------- Console ----------

async function runCommand(command) {
  const out = $('console-output');
  out.append(el('div', { className: 'cmd', textContent: `> ${command}` }));
  try {
    const { output } = await api('POST', '/api/console', { command });
    out.append(el('div', { textContent: output || '(aucune réponse)' }));
  } catch (err) {
    out.append(el('div', { className: 'err', textContent: err.message }));
  }
  out.scrollTop = out.scrollHeight;
}

$('console-form').onsubmit = (event) => {
  event.preventDefault();
  const command = $('console-input').value.trim();
  if (!command) return;
  $('console-input').value = '';
  runCommand(command);
};
document.querySelectorAll('.quick').forEach((button) => (button.onclick = () => runCommand(button.dataset.cmd)));

// ---------- Player files ----------

$('file-input').onchange = (event) => uploadFiles(event.target.files);
$('file-filter').oninput = renderFiles;

function setupDropZone(zone, onFiles) {
  zone.ondragover = (event) => {
    event.preventDefault();
    zone.classList.add('dragging');
  };
  zone.ondragleave = () => zone.classList.remove('dragging');
  zone.ondrop = (event) => {
    event.preventDefault();
    zone.classList.remove('dragging');
    onFiles(event.dataTransfer.files);
  };
}
setupDropZone($('drop-zone'), uploadFiles);

// ---------- Players who logged in to the launcher ----------

const dateFormat = new Intl.DateTimeFormat('fr-CA', { dateStyle: 'medium', timeStyle: 'short' });
const when = (iso) => (iso ? dateFormat.format(new Date(iso)) : '-');

// removable: a ✕ that removes the player from the list and logs their account out of the launcher
function playerCell(name, uuid, removable = false) {
  return el('td', {}, [
    el('span', { className: 'player' }, [
      el('img', { src: `https://mc-heads.net/avatar/${encodeURIComponent(uuid)}/24`, alt: '', width: 24, height: 24 }),
      el('span', { textContent: name }),
      ...(removable
        ? [el('button', { className: 'player-remove', textContent: '✕', title: 'Déconnecter ce compte du launcher et le retirer de la liste', ariaLabel: `Déconnecter ${name}`, onclick: () => removePlayer(name, uuid) })]
        : []),
    ]),
  ]);
}

async function removePlayer(name, uuid) {
  const ok = await ask({
    title: `Déconnecter ${name} du launcher ?`,
    message: 'Il sera retiré de la liste et devra se reconnecter avec son compte Microsoft pour jouer.',
    confirm: 'Déconnecter',
    danger: true,
  });
  if (!ok) return;
  try {
    renderPlayers(await api('POST', '/api/players/remove', { uuid }));
    toast(`${name} déconnecté du launcher`);
  } catch (err) {
    toast(err.message, true);
  }
}

function renderPlayers(data) {
  $('players-off').hidden = data.enabled;
  const now = Date.now();
  const activeSince = (ms) => data.players.filter((p) => now - Date.parse(p.lastSeen) < ms).length;
  $('players-count').textContent = data.players.length;
  $('players-today').textContent = activeSince(24 * 3600_000);
  $('players-week').textContent = activeSince(7 * 24 * 3600_000);
  $('players-empty').hidden = data.players.length > 0;
  $('players-events-empty').hidden = data.events.length > 0;
  $('launcher-players').replaceChildren(
    ...data.players.map((p) =>
      el('tr', {}, [
        playerCell(p.name, p.uuid, true),
        el('td', { textContent: when(p.lastSeen) }),
        el('td', { textContent: when(p.lastLogin) }),
        el('td', { textContent: when(p.lastPlay) }),
        el('td', { textContent: String(p.launches) }),
        el('td', { textContent: p.launcherVersion ? `v${p.launcherVersion}` : '-' }),
      ]),
    ),
  );
  $('players-events').replaceChildren(
    ...data.events.map((e) =>
      el('tr', {}, [
        playerCell(e.name, e.uuid),
        el('td', { textContent: data.labels[e.event] || e.event }),
        el('td', { textContent: when(e.at) }),
        el('td', { textContent: e.version ? `v${e.version}` : '' }),
      ]),
    ),
  );
}

function loadPlayers() {
  return loadTab('players', async () => renderPlayers(await api('GET', '/api/players')));
}

$('btn-players-refresh').onclick = (event) => busy(event.currentTarget, loadPlayers);

// ---------- Stats (play time, deaths, advancements) ----------
function duration(minutes) {
  const m = Math.round(minutes || 0);
  if (m < 60) return `${m} min`;
  const h = Math.floor(m / 60);
  return h < 24 ? `${h} h ${String(m % 60).padStart(2, '0')}` : `${Math.floor(h / 24)} j ${h % 24} h`;
}

function renderStats(data) {
  $('stats-off').hidden = data.enabled;
  const players = data.players;
  $('stats-time').textContent = duration(players.reduce((sum, p) => sum + p.minutes, 0));
  $('stats-players').textContent = players.length;
  $('stats-deaths').textContent = players.reduce((sum, p) => sum + p.deaths, 0);
  $('stats-peak').replaceChildren(
    ...(data.peak?.count ? [String(data.peak.count), el('small', { className: 'muted stats-when', textContent: when(data.peak.at) })] : ['-']),
  );
  $('stats-empty').hidden = players.length > 0;
  $('stats-since').textContent = `Stats depuis le ${when(data.since)}.${data.server?.partial ? ' En ce moment, le serveur ne montre pas tous les joueurs en ligne : le temps de jeu est approximatif.' : ''}`;
  $('stats-list').replaceChildren(
    ...players.map((p, i) => {
      const cell = playerCell(p.name, p.uuid || p.name);
      if (p.online) cell.firstChild.append(el('span', { className: 'stats-online', textContent: 'en ligne' }));
      return el('tr', {}, [
        el('td', { textContent: String(i + 1) }),
        cell,
        el('td', { textContent: duration(p.minutes) }),
        el('td', { textContent: String(p.sessions) }),
        el('td', { textContent: when(p.lastOnline) }),
        el('td', { textContent: String(p.deaths) }),
        el('td', { textContent: p.topCause ? `${p.topCause.text} (${p.topCause.count})` : '-' }),
        el('td', { textContent: String(p.advancements) }),
      ]);
    }),
  );
  $('stats-recent-empty').hidden = data.recent.length > 0;
  $('stats-recent').replaceChildren(
    ...data.recent.map((r) =>
      el('tr', {}, [
        playerCell(r.name, r.uuid || r.name),
        el('td', { textContent: r.kind === 'death' ? `☠ ${r.text}` : `★ ${r.text}` }),
        el('td', { textContent: when(r.at) }),
      ]),
    ),
  );
}

function loadStats() {
  return loadTab('stats', async () => renderStats(await api('GET', '/api/stats')));
}

$('btn-stats-refresh').onclick = (event) => busy(event.currentTarget, loadStats);
$('btn-stats-reset').onclick = async () => {
  const ok = await ask({
    title: 'Remettre toutes les stats à zéro ?',
    message: 'Le temps de jeu, les morts et les progrès de tous les joueurs seront effacés. Impossible d\'annuler.',
    confirm: 'Tout effacer',
    danger: true,
  });
  if (!ok) return;
  try {
    renderStats(await api('POST', '/api/stats/reset'));
    toast('Stats remises à zéro');
  } catch (err) {
    toast(err.message, true);
  }
};
$('btn-players-clear').onclick = async () => {
  const ok = await ask({ title: "Effacer l'historique des activités ?", message: 'La liste des joueurs est gardée.', confirm: 'Effacer', danger: true });
  if (!ok) return;
  try {
    renderPlayers(await api('POST', '/api/players/clear'));
    toast('Historique effacé');
  } catch (err) {
    toast(err.message, true);
  }
};

// ---------- Modpack editor (admin-panel/modpack-editor.js) ----------

const ed = { status: null, files: [], current: null, versionMod: null, timer: null, lastJob: null };
const CHUNK = 8 * 1024 * 1024;

// Sends a file in 8 MB pieces (big exports would be refused in one request). Returns the upload id.
async function sendInPieces(file, onProgress) {
  const id = [...crypto.getRandomValues(new Uint8Array(16))].map((b) => b.toString(16).padStart(2, '0')).join('');
  for (let offset = 0; offset < file.size || offset === 0; offset += CHUNK) {
    const piece = file.slice(offset, offset + CHUNK);
    await api('PUT', `/api/editor/upload?id=${id}&offset=${offset}`, piece, true);
    onProgress?.(Math.min(offset + CHUNK, file.size), file.size);
    if (file.size === 0) break;
  }
  return id;
}

function edProgress(text, done, total) {
  $('ed-progress').hidden = !text;
  $('ed-step').textContent = text || '';
  $('ed-detail').textContent = total ? `${done} / ${total}` : '';
  $('ed-bar').style.width = total ? `${Math.max(3, (done / total) * 100)}%` : '5%';
}

async function loadEditor() {
  try {
    ed.status = await api('GET', '/api/editor');
    renderEditor();
    if (ed.status.job.state === 'running') followEditorJob();
  } catch (err) {
    toast(err.message, true);
  }
}

function renderEditor() {
  const { configured, draft, job } = ed.status;
  const setup = [];
  if (!configured.curseforge) setup.push('ajoute CURSEFORGE_API_KEY sur Render (clé gratuite sur console.curseforge.com → API Keys)');
  if (!configured.github) setup.push('ajoute GITHUB_TOKEN sur Render');
  $('ed-setup').hidden = setup.length === 0;
  $('ed-setup-text').textContent = setup.length ? `Pour utiliser l'éditeur, ${setup.join(' et ')}, puis redéploie le site.` : '';
  $('ed-import-file').disabled = setup.length > 0 || job.state === 'running';
  $('ed-import-file').closest('label').classList.toggle('is-disabled', $('ed-import-file').disabled);
  // The editor's modpack, or else the published version (modpack published from the server's PC)
  $('btn-ed-export').hidden = !ed.status.canExport;
  $('btn-ed-export').title = draft
    ? 'Télécharge le modpack de l\'éditeur au même format que l\'export CurseForge importé'
    : 'Télécharge la version publiée du modpack au format export CurseForge (.zip)';
  $('btn-ed-export').disabled = job.state === 'running';

  $('ed-main').hidden = !draft;
  if (!draft) return;
  $('ed-title').textContent = `${draft.name} · Minecraft ${draft.minecraft} · NeoForge ${draft.neoforge}`;
  $('ed-summary').textContent =
    `Importé le ${when(draft.importedAt)}${draft.publishedAt ? ` · dernière publication : ${draft.version} le ${when(draft.publishedAt)}` : ''}. ` +
    'Réimporter un export remplace la liste des mods et les configurations.';
  $('ed-import-label').textContent = 'Réimporter un export (.zip)';

  const enabled = draft.mods.filter((m) => m.enabled).length;
  $('ed-mods-count').textContent = `(${enabled})`;
  $('ed-files-count').textContent = `(${draft.files})`;
  const changes = draft.edits.length + draft.deleted.length;
  $('ed-pending').replaceChildren(
    el('strong', {}, [
      el('span', { className: `badge ${draft.unpublished ? 'warn' : 'on'}`, textContent: draft.unpublished ? 'Changements pas encore publiés' : 'Tout est publié' }),
    ]),
    el('span', {
      className: 'muted',
      textContent: draft.unpublished
        ? `${enabled} mods activés${changes ? ` · ${changes} configuration(s) modifiée(s)` : ''}. Les joueurs reçoivent les changements quand tu publies.`
        : `Version ${draft.version} : les joueurs l'installent au prochain JOUER.`,
    }),
  );
  const form = $('ed-publish-form');
  if (!form.version.value || form.dataset.from !== draft.version) {
    form.version.value = nextVersion(draft.version);
    form.dataset.from = draft.version;
  }
  $('btn-ed-publish').disabled = job.state === 'running' || draft.missing > 0;
  $('ed-missing').hidden = draft.missing === 0;
  $('ed-missing').textContent = `${draft.missing} mod(s) ne peuvent pas être téléchargés automatiquement (choix de leur auteur sur CurseForge) : clique « Téléverser » sur leur ligne et envoie le .jar (téléchargé depuis leur page CurseForge). La publication est bloquée d'ici là.`;
  renderMods();
}

// 1.0.0 -> 1.0.1 (the admin can change it)
function nextVersion(version) {
  const m = /^(.*?)(\d+)$/.exec(String(version || ''));
  return m ? `${m[1]}${Number(m[2]) + 1}` : '1.0.0';
}

function renderMods() {
  const draft = ed.status.draft;
  const filter = $('ed-mod-filter').value.trim().toLowerCase();
  const mods = draft.mods.filter((m) => !filter || `${m.name} ${m.fileName}`.toLowerCase().includes(filter));
  $('ed-mod-summary').textContent = `${mods.length} / ${draft.mods.length} mods`;
  $('ed-mod-list').replaceChildren(
    ...mods.map((m) => {
      const actions = [];
      if (m.source === 'curseforge') actions.push(el('button', { className: 'ghost small', textContent: 'Version', onclick: () => chooseVersion(m) }));
      if (!m.url || m.source === 'file') actions.push(uploadButton(m.url ? 'Remplacer' : 'Téléverser', (file) => uploadJar(file, m.source === 'curseforge' ? m.id : null)));
      actions.push(el('button', { className: 'ghost small', textContent: m.enabled ? 'Désactiver' : 'Activer', onclick: (e) => busy(e.currentTarget, () => modAction('toggle', m)) }));
      actions.push(el('button', { className: 'danger small', textContent: 'Retirer', onclick: () => modAction('remove', m) }));
      const state = !m.url
        ? el('span', { className: 'badge warn', textContent: 'À téléverser' })
        : el('span', { className: `badge ${m.enabled ? 'on' : 'off'}`, textContent: m.enabled ? (m.source === 'file' ? 'Activé · .jar' : 'Activé') : 'Désactivé' });
      return el('tr', { className: m.enabled ? '' : 'disabled' }, [
        el('td', {}, [m.link ? el('a', { href: m.link, target: '_blank', rel: 'noopener', textContent: m.name }) : el('strong', { textContent: m.name })]),
        el('td', { className: 'mono', textContent: m.folder === 'mods' ? m.fileName : `${m.folder}/${m.fileName}` }),
        el('td', {}, [state]),
        el('td', {}, actions),
      ]);
    }),
  );
  if (!mods.length) {
    $('ed-mod-list').append(el('tr', {}, [el('td', { colSpan: 4, className: 'empty-inline', textContent: filter ? 'Aucun mod ne correspond à la recherche.' : 'Aucun mod.' })]));
  }
}

function uploadButton(text, onFile) {
  const input = el('input', { type: 'file', accept: '.jar', className: 'visually-hidden' });
  input.onchange = () => input.files[0] && onFile(input.files[0]);
  return el('label', { className: 'ghost small file-button' }, [input, el('span', { textContent: text })]);
}

async function modAction(action, mod) {
  if (action === 'remove' && !(await ask({ title: `Retirer ${mod.name} du modpack ?`, message: 'Les joueurs ne l\'auront plus à la prochaine publication.', confirm: 'Retirer', danger: true }))) return;
  try {
    await api('POST', `/api/editor/mods/${action}`, { id: mod.id });
    await loadEditor();
  } catch (err) {
    toast(err.message, true);
  }
}

async function uploadJar(file, id) {
  try {
    edProgress(`Envoi de ${file.name}`, 0, 0);
    const uploadId = await sendInPieces(file, (done, total) => edProgress(`Envoi de ${file.name}`, Math.round(done / 1048576), Math.round(total / 1048576)));
    edProgress(`Envoi de ${file.name} sur GitHub`, 0, 0);
    const { mod } = await api('POST', '/api/editor/mods/upload', { uploadId, fileName: file.name, id });
    toast(`${mod.name} ajouté`);
    await loadEditor();
  } catch (err) {
    toast(err.message, true);
  } finally {
    edProgress('');
  }
}

// Several .jar files: sent one after the other (never at the same time), so the website's memory stays low
// on Render's free plan (512 MB). Each file goes through the disk in 8 MB pieces, then to GitHub as a stream.
async function uploadJars(list) {
  const jars = [...list].filter((f) => /\.jar$/i.test(f.name));
  const skipped = list.length - jars.length;
  if (!jars.length) return toast('Choisis des fichiers .jar', true);
  const failed = [];
  for (const [i, file] of jars.entries()) {
    const label = `${i + 1}/${jars.length} · ${file.name}`;
    try {
      const uploadId = await sendInPieces(file, (done, total) => edProgress(`Envoi ${label}`, Math.round(done / 1048576), Math.round(total / 1048576)));
      edProgress(`Envoi sur GitHub ${label}`, i + 1, jars.length);
      await api('POST', '/api/editor/mods/upload', { uploadId, fileName: file.name });
    } catch (err) {
      failed.push(`${file.name} (${err.message})`);
    }
  }
  edProgress('');
  await loadEditor();
  const added = jars.length - failed.length;
  if (failed.length) toast(`${added} mod(s) ajouté(s), ${failed.length} en échec : ${failed.join(' · ')}`, true);
  else toast(`${added} mod(s) ajouté(s)${skipped ? ` (${skipped} fichier(s) ignoré(s) : pas des .jar)` : ''}`);
}

async function chooseVersion(mod) {
  ed.versionMod = mod;
  $('ed-version-title').textContent = mod.name;
  $('ed-version-mc').textContent = ed.status.draft.minecraft;
  const select = $('ed-version-select');
  select.replaceChildren(el('option', { textContent: 'Chargement...', disabled: true }));
  $('ed-version-dialog').showModal();
  try {
    const { versions, current } = await api('GET', `/api/editor/mods/versions?id=${encodeURIComponent(mod.id)}`);
    const types = { 1: '', 2: ' (bêta)', 3: ' (alpha)' };
    select.replaceChildren(
      ...versions.map((v) =>
        el('option', {
          value: v.fileId,
          selected: v.fileId === current,
          textContent: `${v.displayName}${types[v.releaseType] || ''} · ${new Date(v.date).toLocaleDateString('fr-CA')}${v.fileId === current ? ' · actuelle' : ''}${v.url ? '' : ' · à téléverser'}`,
        }),
      ),
    );
    if (!versions.length) select.replaceChildren(el('option', { textContent: 'Aucune version pour cette version de Minecraft', disabled: true }));
  } catch (err) {
    $('ed-version-dialog').close();
    toast(err.message, true);
  }
}

$('btn-ed-version-cancel').onclick = () => $('ed-version-dialog').close();
$('btn-ed-version-ok').onclick = (event) =>
  busy(event.currentTarget, async () => {
    const fileId = $('ed-version-select').value;
    if (!fileId || !ed.versionMod) return;
    try {
      const { mod } = await api('POST', '/api/editor/mods/version', { id: ed.versionMod.id, fileId: Number(fileId) });
      $('ed-version-dialog').close();
      toast(`${mod.name} : ${mod.fileName}`);
      await loadEditor();
    } catch (err) {
      toast(err.message, true);
    }
  });

$('btn-ed-add').onclick = async () => {
  const input = $('ed-add-input').value.trim();
  if (!input) return $('ed-add-input').focus();
  await busy($('btn-ed-add'), async () => {
    try {
      const { mod } = await api('POST', '/api/editor/mods/add', { input });
      $('ed-add-input').value = '';
      toast(`${mod.name} ajouté (${mod.fileName})`);
      await loadEditor();
    } catch (err) {
      toast(err.message, true);
    }
  });
};
$('ed-add-input').onkeydown = (event) => {
  if (event.key === 'Enter') {
    event.preventDefault();
    $('btn-ed-add').click();
  }
};

$('ed-jar-file').onchange = (event) => {
  const files = [...event.target.files];
  event.target.value = '';
  if (files.length) uploadJars(files);
};
setupDropZone($('ed-mods'), (files) => uploadJars([...files]));
$('ed-mod-filter').oninput = renderMods;

// "Exporter le .zip": the website builds the CurseForge export in the background, then the browser downloads it.
$('btn-ed-export').onclick = async () => {
  try {
    await api('POST', '/api/editor/export');
    ed.lastJob = 'running';
    followEditorJob();
  } catch (err) {
    toast(err.message, true);
  }
};

// Import, publish and export run in the background on the website: follow them.
async function followEditorJob() {
  clearTimeout(ed.timer);
  try {
    ed.status = await api('GET', '/api/editor');
    const { job } = ed.status;
    const finished = ed.lastJob === 'running' && job.state !== 'running';
    ed.lastJob = job.state;
    if (job.state === 'running') {
      edProgress(`${job.step}...`, job.done, job.total);
      renderEditor();
      ed.timer = setTimeout(followEditorJob, 1500);
      return;
    }
    edProgress('');
    renderEditor();
    if (finished && job.state === 'error') toast(job.message, true);
    if (finished && job.state === 'done' && job.kind === 'import') {
      const r = job.result;
      toast(`Modpack importé : ${r.mods} mods, ${r.files} fichiers${r.missing ? ` (${r.missing} à téléverser)` : ''}`);
      ed.files = [];
    }
    if (finished && job.state === 'done' && job.kind === 'export') {
      const { size } = job.result.export;
      toast(`Export prêt (${formatSize(size)}) : téléchargement...`);
      window.location.href = '/api/editor/export'; // the browser saves the .zip
    }
    if (finished && job.state === 'done' && job.kind === 'publish') {
      toast(`Modpack ${job.result.version} publié : les joueurs l'auront au prochain JOUER`);
      ({ pack } = await api('GET', '/api/state'));
      renderModpack();
      loadGithubVersions();
      ed.files = [];
    }
  } catch (err) {
    toast(err.message, true);
  }
}

$('ed-import-file').onchange = async (event) => {
  const file = event.target.files[0];
  event.target.value = '';
  if (!file) return;
  if (
    ed.status?.draft &&
    !(await ask({
      title: 'Réimporter le modpack ?',
      message: 'Réimporter remplace la liste des mods et les configurations (les changements pas encore publiés seront perdus).',
      confirm: 'Réimporter',
      danger: true,
    }))
  ) return;
  try {
    const uploadId = await sendInPieces(file, (done, total) =>
      edProgress(`Envoi de ${file.name} (${formatSize(done)} / ${formatSize(total)})`, done, total),
    );
    await api('POST', '/api/editor/import', { uploadId });
    ed.lastJob = 'running';
    followEditorJob();
  } catch (err) {
    edProgress('');
    toast(err.message, true);
  }
};

$('ed-publish-form').onsubmit = async (event) => {
  event.preventDefault();
  const version = event.target.version.value.trim();
  if (!(await ask({ title: `Publier le modpack ${version} ?`, message: "Tous les joueurs l'installeront au prochain JOUER.", confirm: 'Publier' }))) return;
  try {
    await api('POST', '/api/editor/publish', { version });
    ed.lastJob = 'running';
    followEditorJob();
  } catch (err) {
    toast(err.message, true);
  }
};

// ---- Configuration files ----

document.querySelectorAll('.ed-tab').forEach((button) => {
  button.onclick = () => {
    document.querySelectorAll('.ed-tab').forEach((b) => {
      b.classList.toggle('active', b === button);
      b.setAttribute('aria-selected', String(b === button));
    });
    $('ed-mods').hidden = button.dataset.ed !== 'mods';
    $('ed-files').hidden = button.dataset.ed !== 'files';
    if (button.dataset.ed === 'files') loadEditorFiles();
  };
});

async function loadEditorFiles() {
  try {
    ({ files: ed.files } = await api('GET', '/api/editor/files'));
    renderEditorFiles();
  } catch (err) {
    toast(err.message, true);
  }
}

function renderEditorFiles() {
  const filter = $('ed-file-filter').value.trim().toLowerCase();
  const shown = ed.files.filter((f) => !filter || f.path.toLowerCase().includes(filter)).slice(0, 400);
  $('ed-file-list').replaceChildren(
    ...shown.map((f) =>
      el('li', {}, [
        el('button', { className: ed.current?.path === f.path ? 'active' : '', title: f.path, onclick: () => openEditorFile(f.path) }, [
          document.createTextNode(f.path),
          ...(f.state ? [el('span', { className: 'state', textContent: f.state })] : []),
        ]),
      ]),
    ),
    ...(shown.length === 400 ? [el('li', { className: 'muted', textContent: 'Affine la recherche pour voir les autres fichiers.' })] : []),
    ...(shown.length === 0 ? [el('li', { className: 'muted', textContent: filter ? 'Aucun fichier ne correspond.' : 'Aucun fichier.' })] : []),
  );
}

$('ed-file-filter').oninput = renderEditorFiles;

async function openEditorFile(filePath) {
  try {
    const file = await api('GET', `/api/editor/file?path=${encodeURIComponent(filePath)}`);
    ed.current = file;
    const info = ed.files.find((f) => f.path === filePath);
    $('ed-file-path').textContent = filePath;
    $('ed-file-content').value = file.binary ? '' : file.content;
    $('ed-file-content').disabled = Boolean(file.binary);
    $('ed-file-info').textContent = file.binary
      ? `Fichier binaire (${formatSize(file.size)}) : utilise « Téléverser » avec le même chemin pour le remplacer.`
      : info?.state ? `Modifié sur le site, pas encore publié.` : '';
    $('btn-ed-save').disabled = Boolean(file.binary);
    $('btn-ed-delete').hidden = false;
    $('btn-ed-revert').hidden = !info?.state;
    renderEditorFiles();
  } catch (err) {
    toast(err.message, true);
  }
}

async function saveEditorFile(filePath, body) {
  await api('PUT', `/api/editor/file?path=${encodeURIComponent(filePath)}`, body, true);
  await Promise.all([loadEditorFiles(), loadEditor()]);
}

$('btn-ed-save').onclick = (event) =>
  busy(event.currentTarget, async () => {
    if (!ed.current) return;
    try {
      await saveEditorFile(ed.current.path, new Blob([$('ed-file-content').value]));
      toast('Enregistré (sera envoyé aux joueurs à la prochaine publication)');
      openEditorFile(ed.current.path);
    } catch (err) {
      toast(err.message, true);
    }
  });

$('btn-ed-delete').onclick = async () => {
  if (!ed.current || !(await ask({ title: `Supprimer ${ed.current.path} du modpack ?`, message: 'Le fichier sera retiré chez les joueurs à la prochaine publication.', confirm: 'Supprimer', danger: true }))) return;
  try {
    await api('DELETE', `/api/editor/file?path=${encodeURIComponent(ed.current.path)}`);
    ed.current = null;
    $('ed-file-path').textContent = 'Choisis un fichier dans la liste';
    $('ed-file-content').value = '';
    $('btn-ed-save').disabled = true;
    $('btn-ed-delete').hidden = true;
    $('btn-ed-revert').hidden = true;
    await Promise.all([loadEditorFiles(), loadEditor()]);
    toast('Supprimé (à la prochaine publication)');
  } catch (err) {
    toast(err.message, true);
  }
};

$('btn-ed-revert').onclick = async () => {
  if (!ed.current) return;
  try {
    await api('POST', '/api/editor/file/revert', { path: ed.current.path });
    await Promise.all([loadEditorFiles(), loadEditor()]);
    openEditorFile(ed.current.path).catch(() => {});
    toast('Changements annulés');
  } catch (err) {
    toast(err.message, true);
  }
};

$('btn-ed-new').onclick = async () => {
  const answer = await ask({
    title: 'Nouveau fichier',
    confirm: 'Créer',
    fields: [{ name: 'path', label: 'Chemin du nouveau fichier', placeholder: 'config/monmod-client.toml' }],
  });
  const filePath = answer?.path?.trim();
  if (!filePath) return;
  try {
    await saveEditorFile(filePath, new Blob(['']));
    openEditorFile(filePath.replace(/\\/g, '/').replace(/^\/+/, ''));
  } catch (err) {
    toast(err.message, true);
  }
};

$('ed-file-upload').onchange = async (event) => {
  const file = event.target.files[0];
  event.target.value = '';
  if (!file) return;
  const answer = await ask({
    title: `Téléverser ${file.name}`,
    confirm: 'Téléverser',
    fields: [{ name: 'path', label: 'Chemin dans le modpack', value: ed.current ? ed.current.path : `config/${file.name}` }],
  });
  const target = answer?.path;
  if (!target) return;
  try {
    const uploadId = await sendInPieces(file, (done, total) => edProgress(`Envoi de ${file.name}`, Math.round(done / 1024), Math.round(total / 1024)));
    edProgress(`Enregistrement de ${target}`, 0, 0);
    await api('POST', '/api/editor/file/upload', { uploadId, path: target.trim() });
    await Promise.all([loadEditorFiles(), loadEditor()]);
    toast(`${target} enregistré`);
  } catch (err) {
    toast(err.message, true);
  } finally {
    edProgress('');
  }
};

// ---------- Accounts ----------

// Checkboxes for the permissions; the ones this account doesn't have can't be given.
function permissionBoxes(checked = []) {
  return Object.entries(permissionNames).map(([key, label]) =>
    el('label', { className: 'check' }, [
      el('input', { type: 'checkbox', value: key, checked: checked.includes(key), disabled: !can(key) }),
      el('span', { textContent: label }),
    ]),
  );
}

const checkedPermissions = (container) => [...container.querySelectorAll('input[type=checkbox]:checked')].map((b) => b.value);

function renderAccounts({ owner, accounts }) {
  $('account-form-perms').replaceChildren(...permissionBoxes());
  const ownerCard = el('div', { className: 'card account' }, [
    el('div', { className: 'account-head' }, [
      el('div', {}, [el('strong', { textContent: owner }), el('span', { className: 'badge on', textContent: 'Propriétaire · tout' })]),
    ]),
  ]);
  const cards = accounts.map((account) => {
    const perms = el('div', { className: 'perm-grid' }, permissionBoxes(account.permissions));
    const self = account.name.toLowerCase() === me.name.toLowerCase();
    if (self) perms.querySelectorAll('input').forEach((box) => (box.disabled = true));
    const created = account.createdAt ? `Créé le ${new Date(account.createdAt).toLocaleDateString('fr-CA')} par ${account.createdBy}` : '';
    return el('div', { className: 'card account' }, [
      el('div', { className: 'account-head' }, [
        el('div', {}, [el('strong', { textContent: account.name }), el('small', { className: 'muted', textContent: created })]),
        el('div', { className: 'actions' }, [
          el('button', { className: 'ghost small', textContent: 'Nouveau mot de passe', onclick: () => resetAccountPassword(account.name) }),
          ...(self ? [] : [el('button', { className: 'danger small', textContent: 'Supprimer', onclick: () => deleteAccount(account.name) })]),
        ]),
      ]),
      perms,
      ...(self
        ? [el('p', { className: 'hint', textContent: 'C\'est ton compte : un autre compte avec la permission « Comptes » peut changer tes permissions.' })]
        : [el('div', { className: 'actions' }, [
            el('button', { className: 'primary small', textContent: 'Enregistrer les permissions', onclick: (e) => busy(e.currentTarget, () => saveAccount(account.name, checkedPermissions(perms))) }),
          ])]),
    ]);
  });
  $('account-list').replaceChildren(ownerCard, ...cards);
}

function loadAccounts() {
  return loadTab('accounts', async () => renderAccounts(await api('GET', '/api/accounts')));
}

$('account-form').onsubmit = async (event) => {
  event.preventDefault();
  const form = event.target;
  if (!form.reportValidity()) return;
  await busy(form.querySelector('[type=submit]'), async () => {
    try {
      renderAccounts(await api('POST', '/api/accounts', {
        name: form.name.value.trim(),
        password: form.password.value,
        permissions: checkedPermissions($('account-form-perms')),
      }));
      toast(`Compte ${form.name.value.trim()} créé`);
      form.reset();
    } catch (err) {
      toast(err.message, true);
    }
  });
};

async function saveAccount(name, permissions) {
  try {
    renderAccounts(await api('PUT', '/api/accounts', { name, permissions }));
    toast(`Permissions de ${name} enregistrées`);
  } catch (err) {
    toast(err.message, true);
  }
}

async function resetAccountPassword(name) {
  const answer = await ask({
    title: `Nouveau mot de passe pour ${name}`,
    confirm: 'Changer',
    fields: [{ name: 'password', label: 'Nouveau mot de passe', type: 'password', minlength: 8, placeholder: '8 caractères minimum' }],
  });
  if (!answer) return;
  try {
    renderAccounts(await api('PUT', '/api/accounts', { name, password: answer.password }));
    toast(`Mot de passe de ${name} changé`);
  } catch (err) {
    toast(err.message, true);
  }
}

async function deleteAccount(name) {
  const ok = await ask({ title: `Supprimer le compte ${name} ?`, message: 'Il sera déconnecté tout de suite.', confirm: 'Supprimer', danger: true });
  if (!ok) return;
  try {
    renderAccounts(await api('DELETE', `/api/accounts?name=${encodeURIComponent(name)}`));
    toast(`Compte ${name} supprimé`);
  } catch (err) {
    toast(err.message, true);
  }
}

$('btn-my-password').onclick = async () => {
  const answer = await ask({
    title: 'Changer mon mot de passe',
    confirm: 'Changer',
    fields: [
      { name: 'current', label: 'Mot de passe actuel', type: 'password' },
      { name: 'password', label: 'Nouveau mot de passe', type: 'password', minlength: 8, placeholder: '8 caractères minimum' },
    ],
  });
  if (!answer) return;
  try {
    await api('POST', '/api/me/password', { current: answer.current, password: answer.password });
    toast('Mot de passe changé');
  } catch (err) {
    toast(err.message, true);
  }
};

// ---------- Photos of the launcher's background carousel ----------

const galleryImage = (id, pending = false) => `/api/gallery/image?id=${encodeURIComponent(id)}${pending ? '&pending=1' : ''}`;

function renderGallery({ photos, requests }) {
  const visible = photos.filter((p) => p.visible).length;
  $('gallery-summary').textContent = photos.length ? `· ${visible} visible(s) sur ${photos.length}` : '';
  $('gallery-empty').hidden = photos.length > 0;
  $('gallery-photos').replaceChildren(
    ...photos.map((photo, i) =>
      el('div', { className: `photo${photo.visible ? '' : ' hidden-photo'}` }, [
        el('img', { src: galleryImage(photo.id), alt: photo.name, loading: 'lazy' }),
        el('div', { className: 'photo-info' }, [
          el('strong', { textContent: photo.name }),
          el('small', { className: 'muted', textContent: `${photo.player ? `Proposée par ${photo.player}` : `Ajoutée par ${photo.addedBy}`}${photo.visible ? '' : ' · cachée'}` }),
        ]),
        el('div', { className: 'photo-actions' }, [
          el('button', { className: 'ghost small', textContent: '←', title: 'Plus tôt dans le carrousel', ariaLabel: 'Plus tôt dans le carrousel', disabled: i === 0, onclick: () => galleryAction('POST', '/api/gallery/move', { id: photo.id, direction: -1 }) }),
          el('button', { className: 'ghost small', textContent: '→', title: 'Plus tard dans le carrousel', ariaLabel: 'Plus tard dans le carrousel', disabled: i === photos.length - 1, onclick: () => galleryAction('POST', '/api/gallery/move', { id: photo.id, direction: 1 }) }),
          el('button', {
            className: 'ghost small',
            textContent: photo.visible ? 'Cacher' : 'Afficher',
            onclick: () => galleryAction('POST', '/api/gallery/visible', { id: photo.id, visible: !photo.visible }),
          }),
          el('button', {
            className: 'danger small',
            textContent: 'Supprimer',
            onclick: async () => {
              const ok = await ask({ title: `Supprimer « ${photo.name} » ?`, message: 'La photo sera retirée du carrousel du launcher.', confirm: 'Supprimer', danger: true });
              if (ok) galleryAction('DELETE', `/api/gallery?id=${encodeURIComponent(photo.id)}`, undefined, 'Photo supprimée');
            },
          }),
        ]),
      ]),
    ),
  );
  $('gallery-requests-card').hidden = requests.length === 0;
  $('gallery-requests-count').textContent = String(requests.length);
  setGalleryCount(requests.length);
  $('gallery-requests').replaceChildren(
    ...requests.map((request) =>
      el('div', { className: 'photo' }, [
        el('a', { href: galleryImage(request.id, true), target: '_blank', ariaLabel: `Voir la photo de ${request.player} en grand` }, [el('img', { src: galleryImage(request.id, true), alt: request.name, loading: 'lazy' })]),
        el('div', { className: 'photo-info' }, [
          el('strong', { textContent: request.player }),
          el('small', { className: 'muted', textContent: `${request.name} · ${when(request.sentAt)}` }),
        ]),
        el('div', { className: 'photo-actions' }, [
          el('button', { className: 'primary small', textContent: 'Approuver', onclick: () => galleryAction('POST', '/api/gallery/approve', { id: request.id }, `Photo de ${request.player} ajoutée au carrousel`) }),
          el('button', {
            className: 'danger small',
            textContent: 'Refuser',
            onclick: async () => {
              const ok = await ask({ title: `Refuser la photo de ${request.player} ?`, message: 'La demande sera supprimée.', confirm: 'Refuser', danger: true });
              if (ok) galleryAction('POST', '/api/gallery/deny', { id: request.id }, 'Demande refusée');
            },
          }),
        ]),
      ]),
    ),
  );
}

// Pending players' photos: a counter next to "Photos" in the menu.
function setGalleryCount(n) {
  $('nav-gallery-count').hidden = !n;
  $('nav-gallery-count').textContent = String(n);
  $('nav-gallery-count').title = `${n} demande(s) des joueurs`;
}
async function refreshGalleryCount() {
  try {
    setGalleryCount((await api('GET', '/api/gallery')).requests.length);
  } catch {
    // only a hint
  }
}

function loadGallery() {
  return loadTab('gallery', async () => renderGallery(await api('GET', '/api/gallery')));
}

async function galleryAction(method, url, body, done) {
  try {
    renderGallery(await api(method, url, body));
    if (done) toast(done);
  } catch (err) {
    toast(err.message, true);
  }
}

// Drag and drop (or click): the photos are sent one after the other.
async function uploadPhotos(fileList) {
  const images = [...fileList].filter((f) => /^image\/(jpeg|png|webp)$/.test(f.type));
  if (images.length < fileList.length) toast('Seules les photos JPG, PNG ou WEBP sont acceptées', true);
  let added = 0;
  for (const [i, file] of images.entries()) {
    $('gallery-progress').textContent = `Envoi ${i + 1} / ${images.length} : ${file.name}`;
    try {
      renderGallery(await api('PUT', `/api/gallery/upload?name=${encodeURIComponent(file.name.replace(/\.[^.]+$/, ''))}`, file, true));
      added++;
    } catch (err) {
      toast(`${file.name} : ${err.message}`, true);
    }
  }
  $('gallery-progress').textContent = '';
  if (added) toast(`${added} photo(s) ajoutée(s)`);
}

$('gallery-file').onchange = (event) => {
  uploadPhotos(event.target.files);
  event.target.value = '';
};
const drop = $('gallery-drop');
drop.addEventListener('dragover', (event) => {
  event.preventDefault();
  drop.classList.add('over');
});
drop.addEventListener('dragleave', () => drop.classList.remove('over'));
drop.addEventListener('drop', (event) => {
  event.preventDefault();
  drop.classList.remove('over');
  uploadPhotos(event.dataTransfer.files);
});

// ---------- Launcher stats (anonymous telemetry of the Electron and Rust launchers) ----------

const lx = { data: null, filter: { q: '', launcher: '', channel: '', os: '' }, shown: 50, day: null };
const nf = new Intl.NumberFormat('fr-CA');
const pf = new Intl.NumberFormat('fr-CA', { style: 'percent', maximumFractionDigits: 0 });
const num = (n) => nf.format(Number(n) || 0);
const pct = (part, total) => (total ? pf.format(part / total) : '-');
const LAUNCHER_NAMES = { electron: 'Electron', rust: 'Rust' };
const CHANNEL_NAMES = { official: 'Officiel', beta: 'Bêta' };
const OS_NAMES = { windows: 'Windows', linux: 'Linux', macos: 'macOS' };
const OUTCOME_NAMES = { success: 'Transféré', failed: 'Échec', rolled_back: 'Retour arrière' };
const dayFormat = new Intl.DateTimeFormat('fr-CA', { day: 'numeric', month: 'short', timeZone: 'UTC' });
const dayLong = new Intl.DateTimeFormat('fr-CA', { weekday: 'long', day: 'numeric', month: 'long', timeZone: 'UTC' });
const fmtDay = (date, long = false) => (long ? dayLong : dayFormat).format(new Date(`${date}T00:00:00Z`));
function fmtMs(ms) {
  if (ms === null || ms === undefined || Number.isNaN(Number(ms))) return '-';
  if (ms < 1000) return `${Math.round(ms)} ms`;
  if (ms < 60_000) return `${(ms / 1000).toLocaleString('fr-CA', { maximumFractionDigits: 1 })} s`;
  return `${Math.floor(ms / 60_000)} min ${String(Math.round((ms % 60_000) / 1000)).padStart(2, '0')} s`;
}
function ago(iso) {
  if (!iso) return '-';
  const s = (Date.now() - Date.parse(iso)) / 1000;
  if (s < 90) return 'à l\'instant';
  if (s < 3600) return `il y a ${Math.round(s / 60)} min`;
  if (s < 86400) return `il y a ${Math.round(s / 3600)} h`;
  if (s < 30 * 86400) return `il y a ${Math.round(s / 86400)} j`;
  return when(iso);
}

function svg(tag, attrs = {}, children = []) {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [key, value] of Object.entries(attrs)) if (value !== undefined && value !== null) node.setAttribute(key, value);
  node.append(...children);
  return node;
}

// Shared tooltip: [data-tip] elements show it on hover, focus or tap. Charts call showTip() directly.
function showTip(content, x, y) {
  const tip = $('tip');
  tip.replaceChildren(...(Array.isArray(content) ? content : [content]));
  tip.hidden = false;
  const rect = tip.getBoundingClientRect();
  const left = Math.min(Math.max(8, x - rect.width / 2), window.innerWidth - rect.width - 8);
  const top = y - rect.height - 12 < 8 ? y + 16 : y - rect.height - 12;
  tip.style.left = `${left}px`;
  tip.style.top = `${top}px`;
}
const hideTip = () => ($('tip').hidden = true);
function tipFor(target) {
  const rect = target.getBoundingClientRect();
  showTip(el('span', { textContent: target.dataset.tip }), rect.left + rect.width / 2, rect.top);
}
document.addEventListener('pointerover', (event) => {
  const target = event.target.closest?.('[data-tip]');
  if (target && event.pointerType === 'mouse') tipFor(target);
});
document.addEventListener('pointerout', (event) => {
  if (event.target.closest?.('[data-tip]') && event.pointerType === 'mouse') hideTip();
});
document.addEventListener('focusin', (event) => {
  const target = event.target.closest?.('[data-tip]');
  if (target) tipFor(target);
});
document.addEventListener('focusout', (event) => {
  if (event.target.closest?.('[data-tip]')) hideTip();
});
document.addEventListener('click', (event) => {
  const target = event.target.closest?.('[data-tip]');
  if (target) tipFor(target);
  else if (!event.target.closest?.('.chart')) hideTip();
});
window.addEventListener('scroll', hideTip, { passive: true });

function loadLauncherStats() {
  return loadTab('launcher', async () => {
    if (!lx.data) $('lx-body').replaceChildren(lxSkeleton());
    try {
      lx.data = await api('GET', '/api/launcher/stats');
    } catch (err) {
      if (!lx.data) $('lx-body').replaceChildren();
      throw err.status === 404 ? new Error('le site ne connaît pas encore les stats du launcher (mise à jour du serveur requise)') : err;
    }
    renderLauncher();
  });
}
$('btn-lx-refresh').onclick = (event) => busy(event.currentTarget, loadLauncherStats);

function lxSkeleton() {
  return el('div', { className: 'lx', ariaLabel: 'Chargement' }, [
    el('div', { className: 'lx-kpis' }, [1, 2, 3, 4].map(() => el('div', { className: 'skeleton kpi-skel' }))),
    el('div', { className: 'skeleton chart-skel' }),
  ]);
}

function lxIsEmpty(d) {
  const daily = (d.daily || []).some((x) => x.starts || x.launches || x.errors || x.probes || x.migrations || x.active);
  return !d.installs?.length && !d.active?.d30 && !daily;
}

function renderLauncher() {
  const d = lx.data;
  $('lx-updated').textContent = d.generatedAt ? `Données de ${new Date(d.generatedAt).toLocaleTimeString('fr-CA', { hour: '2-digit', minute: '2-digit' })}` : '';
  if (lxIsEmpty(d)) {
    $('lx-body').replaceChildren(
      el('div', { className: 'empty-state lx-empty' }, [
        icon('rocket', 'ic big'),
        el('strong', { textContent: 'Les données arriveront avec la 1.5.1' }),
        el('p', {
          className: 'muted',
          textContent:
            'Dès que les joueurs auront le launcher 1.5.1 (ou le nouveau launcher), tu verras ici les launchers actifs, les versions, le test de compatibilité et le transfert vers le nouveau launcher.',
        }),
      ]),
    );
    return;
  }
  const versions = d.versions || [];
  const total = versions.reduce((s, v) => s + v.count, 0);
  const rust = versions.filter((v) => v.launcher === 'rust').reduce((s, v) => s + v.count, 0);
  const probe = d.probe || { ok: 0, fail: 0, reasons: [] };
  const probed = probe.ok + probe.fail;

  const kpis = el('div', { className: 'lx-kpis' }, [
    el('div', { className: 'kpi hero' }, [
      el('div', {}, [el('span', { className: 'kpi-label', textContent: 'Launchers actifs' }), el('p', { className: 'kpi-foot', textContent: 'Installations vues au moins une fois' })]),
      el('div', { className: 'kpi-trio' }, [
        ['24 h', d.active?.d1],
        ['7 jours', d.active?.d7],
        ['30 jours', d.active?.d30],
      ].map(([label, value]) => el('div', {}, [el('strong', { textContent: num(value) }), el('span', { className: 'kpi-foot', textContent: label })]))),
    ]),
    el('div', { className: 'kpi' }, [
      el('span', { className: 'kpi-label', textContent: 'Sur le nouveau launcher' }),
      el('strong', { textContent: pct(rust, total) }),
      el('div', { className: 'kpi-meter', role: 'img', ariaLabel: `${rust} sur ${total}` }, [meterFill(rust, total)]),
      el('span', { className: 'kpi-foot', textContent: `${num(rust)} sur ${num(total)} (30 j)` }),
    ]),
    el('div', { className: 'kpi' }, [
      el('span', { className: 'kpi-label', textContent: 'Test de compatibilité OK' }),
      el('strong', { textContent: pct(probe.ok, probed) }),
      el('div', { className: 'kpi-meter', role: 'img', ariaLabel: `${probe.ok} sur ${probed}` }, [meterFill(probe.ok, probed)]),
      el('span', { className: 'kpi-foot', textContent: `${num(probe.ok)} sur ${num(probed)} testés` }),
    ]),
    el('div', { className: 'kpi' }, [
      el('span', { className: 'kpi-label', textContent: 'Erreurs (30 j)' }),
      el('strong', { textContent: num((d.daily || []).reduce((s, x) => s + (x.errors || 0), 0)) }),
      el('span', { className: 'kpi-foot', textContent: `${num((d.errors || []).length)} code(s) différent(s)` }),
    ]),
  ]);

  $('lx-body').replaceChildren(
    el('div', { className: 'lx' }, [
      kpis,
      lxDailyCard(d.daily || []),
      el('div', { className: 'grid-2' }, [lxVersionsCard(versions, total), lxOsCard(d.os || [])]),
      el('div', { className: 'grid-2' }, [lxProbeCard(probe), lxFunnelCard(d.migration || {})]),
      lxDurationsCard(d.durations || {}),
      lxErrorsCard(d.errors || []),
      lxInstallsCard(),
    ]),
  );
  drawDaily();
}

function meterFill(part, total) {
  const fill = el('i');
  fill.style.width = `${total ? Math.round((part / total) * 100) : 0}%`;
  return fill;
}

function card(title, sub, children) {
  return el('div', { className: 'card' }, [
    el('h2', { className: 'card-title', textContent: title }),
    ...(sub ? [el('p', { className: 'hint card-sub', textContent: sub })] : []),
    ...children,
  ]);
}

// ---- Daily activity: 3 lines (starts, game launches, errors), crosshair + tooltip on hover/tap, arrows on keyboard ----

const DAILY_SERIES = [
  { key: 'starts', label: 'Démarrages', sw: 'sw-sky' },
  { key: 'launches', label: 'Lancements du jeu', sw: 'sw-green' },
  { key: 'errors', label: 'Erreurs', sw: 'sw-red', dash: true },
];

function lxDailyCard(daily) {
  const totals = Object.fromEntries(DAILY_SERIES.map((s) => [s.key, daily.reduce((sum, x) => sum + (x[s.key] || 0), 0)]));
  return card('Activité par jour', '30 derniers jours. Touche ou survole le graphique pour voir un jour.', [
    el('div', { className: 'legend' }, DAILY_SERIES.map((s) =>
      el('span', {}, [el('i', { className: `sw line ${s.dash ? 'dash' : s.sw}` }), `${s.label} · ${num(totals[s.key])}`]),
    )),
    el('div', { className: 'chart-wrap', id: 'lx-daily' }),
    el('details', { className: 'table-view' }, [
      el('summary', { className: 'hint', textContent: 'Voir les chiffres en tableau' }),
      el('table', { className: 'files compact-table' }, [
        el('thead', {}, [el('tr', {}, ['Jour', 'Actifs', 'Démarrages', 'Lancements', 'Erreurs', 'Tests', 'Transferts'].map((t) => el('th', { textContent: t })))]),
        labeled(el('tbody', {}, [...daily].reverse().map((x) =>
          el('tr', {}, [fmtDay(x.date), x.active, x.starts, x.launches, x.errors, x.probes, x.migrations].map((v, i) =>
            el('td', { textContent: i === 0 ? v : num(v) }),
          )),
        ))),
      ]),
    ]),
  ]);
}

let dailyResize = null;
function drawDaily() {
  const wrap = $('lx-daily');
  if (!wrap) return;
  const daily = lx.data.daily || [];
  const width = Math.max(280, wrap.clientWidth);
  const height = width < 500 ? 190 : 240;
  const pad = { l: 34, r: 10, t: 10, b: 26 };
  const plotW = width - pad.l - pad.r;
  const plotH = height - pad.t - pad.b;
  const max = Math.max(1, ...daily.flatMap((x) => DAILY_SERIES.map((s) => x[s.key] || 0)));
  const step = niceStep(max / 4);
  const top = Math.ceil(max / step) * step;
  const n = daily.length;
  const xAt = (i) => pad.l + (n <= 1 ? plotW / 2 : (i / (n - 1)) * plotW);
  const yAt = (v) => pad.t + plotH - (v / top) * plotH;

  const grid = [];
  for (let v = 0; v <= top; v += step) {
    grid.push(svg('line', { class: 'grid', x1: pad.l, x2: width - pad.r, y1: yAt(v), y2: yAt(v) }));
    grid.push(svg('text', { class: 'axis-label', x: pad.l - 6, y: yAt(v) + 4, 'text-anchor': 'end' }, [num(v)]));
  }
  const labelEvery = width < 500 ? 7 : 5;
  daily.forEach((x, i) => {
    if ((n - 1 - i) % labelEvery === 0) {
      grid.push(svg('text', { class: 'axis-label', x: xAt(i), y: height - 6, 'text-anchor': i === 0 ? 'start' : i === n - 1 ? 'end' : 'middle' }, [fmtDay(x.date)]));
    }
  });
  const path = (key) => daily.map((x, i) => `${i ? 'L' : 'M'}${xAt(i).toFixed(1)},${yAt(x[key] || 0).toFixed(1)}`).join('');
  const area = n ? `${path('starts')}L${xAt(n - 1).toFixed(1)},${yAt(0)}L${xAt(0).toFixed(1)},${yAt(0)}Z` : '';
  const cross = svg('line', { class: 'cross', y1: pad.t, y2: pad.t + plotH, visibility: 'hidden' });
  const dots = DAILY_SERIES.map((s) => svg('circle', { class: `dot dot-${s.key}`, r: 4.5, visibility: 'hidden' }));
  const chart = svg('svg', {
    class: 'chart',
    viewBox: `0 0 ${width} ${height}`,
    width,
    height,
    tabindex: 0,
    role: 'img',
    'aria-label': `Activité des 30 derniers jours. Utilise les flèches pour parcourir les jours.`,
  }, [
    svg('defs', {}, [
      svg('linearGradient', { id: 'lx-grad-starts', x1: 0, y1: 0, x2: 0, y2: 1 }, [
        svg('stop', { offset: 0, 'stop-color': '#7cc4ff', 'stop-opacity': 0.22 }),
        svg('stop', { offset: 1, 'stop-color': '#7cc4ff', 'stop-opacity': 0 }),
      ]),
    ]),
    ...grid,
    svg('path', { class: 'area-starts', d: area }),
    ...DAILY_SERIES.map((s) => svg('path', { class: `series s-${s.key}`, d: path(s.key) })),
    cross,
    ...dots,
    svg('rect', { class: 'hit', x: pad.l - 6, y: 0, width: plotW + 12, height: pad.t + plotH }),
  ]);

  const select = (i, clientPoint) => {
    if (i === null || !daily[i]) {
      cross.setAttribute('visibility', 'hidden');
      dots.forEach((dot) => dot.setAttribute('visibility', 'hidden'));
      lx.day = null;
      return hideTip();
    }
    lx.day = i;
    const x = daily[i];
    cross.setAttribute('x1', xAt(i));
    cross.setAttribute('x2', xAt(i));
    cross.setAttribute('visibility', 'visible');
    DAILY_SERIES.forEach((s, k) => {
      dots[k].setAttribute('cx', xAt(i));
      dots[k].setAttribute('cy', yAt(x[s.key] || 0));
      dots[k].setAttribute('visibility', 'visible');
    });
    const rect = chart.getBoundingClientRect();
    const px = clientPoint ? clientPoint.x : rect.left + (xAt(i) / width) * rect.width;
    const py = rect.top + (Math.min(...DAILY_SERIES.map((s) => yAt(x[s.key] || 0))) / height) * rect.height;
    const row = (label, value, sw) =>
      el('div', { className: 'tip-row' }, [el('span', {}, [...(sw ? [el('i', { className: `sw ${sw}` })] : []), label]), el('b', { textContent: num(value) })]);
    showTip([
      el('strong', { textContent: fmtDay(x.date, true) }),
      ...DAILY_SERIES.map((s) => row(s.label, x[s.key], s.sw)),
      row('Launchers actifs', x.active),
      row('Tests de compatibilité', x.probes),
      row('Transferts', x.migrations),
    ], px, py);
  };
  const indexAt = (clientX) => {
    const rect = chart.getBoundingClientRect();
    const x = ((clientX - rect.left) / rect.width) * width;
    return Math.max(0, Math.min(n - 1, Math.round(((x - pad.l) / plotW) * (n - 1))));
  };
  chart.addEventListener('pointermove', (event) => select(indexAt(event.clientX), { x: event.clientX }));
  chart.addEventListener('pointerdown', (event) => select(indexAt(event.clientX), { x: event.clientX }));
  chart.addEventListener('pointerleave', (event) => event.pointerType === 'mouse' && select(null));
  chart.addEventListener('blur', () => select(null));
  chart.addEventListener('keydown', (event) => {
    if (!n) return;
    const keys = { ArrowLeft: -1, ArrowRight: 1, Home: -Infinity, End: Infinity };
    if (!(event.key in keys)) return;
    event.preventDefault();
    const current = lx.day === null ? n - 1 : lx.day;
    select(Math.max(0, Math.min(n - 1, current + keys[event.key])));
  });
  wrap.replaceChildren(chart);
}
function niceStep(raw) {
  if (raw <= 1) return 1;
  const pow = 10 ** Math.floor(Math.log10(raw));
  const f = raw / pow;
  return (f <= 1 ? 1 : f <= 2 ? 2 : f <= 5 ? 5 : 10) * pow;
}
window.addEventListener('resize', () => {
  clearTimeout(dailyResize);
  dailyResize = setTimeout(() => !$('tab-launcher').hidden && lx.data && drawDaily(), 150);
});

function barRow({ label, badges = [], value, total, fill, tip }) {
  const track = el('div', { className: 'bar-track' }, [el('i', { className: fill })]);
  track.firstChild.style.width = `${total ? Math.max(1.5, (value / total) * 100) : 0}%`;
  return el('div', { className: 'bar-row', tabIndex: 0, dataset: { tip: tip || `${label} : ${num(value)} (${pct(value, total)})` } }, [
    el('div', { className: 'bar-label' }, [el('span', { textContent: label }), ...badges]),
    el('div', { className: 'bar-value' }, [num(value), el('small', { textContent: pct(value, total) })]),
    track,
  ]);
}
function setDataset(node, data) {
  Object.assign(node.dataset, data);
  return node;
}

function lxVersionsCard(versions, total) {
  const byLauncher = { electron: 0, rust: 0 };
  versions.forEach((v) => (byLauncher[v.launcher] = (byLauncher[v.launcher] || 0) + v.count));
  const split = el('div', { className: 'split', role: 'img', ariaLabel: `Electron ${byLauncher.electron}, Rust ${byLauncher.rust}` }, [
    ...['electron', 'rust'].filter((k) => byLauncher[k]).map((k) => {
      const part = setDataset(el('i', { className: k === 'rust' ? 'fill-green' : 'fill-sky', tabIndex: 0 }), { tip: `${LAUNCHER_NAMES[k]} : ${num(byLauncher[k])} (${pct(byLauncher[k], total)})` });
      part.style.width = `${(byLauncher[k] / total) * 100}%`;
      return part;
    }),
  ]);
  const sorted = [...versions].sort((a, b) => (a.launcher === b.launcher ? b.count - a.count : a.launcher === 'rust' ? -1 : 1));
  return card('Versions', 'Installations vues dans les 30 derniers jours, par leur dernière version.', [
    el('div', { className: 'legend' }, [
      el('span', {}, [el('i', { className: 'sw sw-sky' }), `Electron (ancien) · ${num(byLauncher.electron)}`]),
      el('span', {}, [el('i', { className: 'sw sw-green' }), `Rust (nouveau) · ${num(byLauncher.rust)}`]),
    ]),
    split,
    sorted.length
      ? el('div', { className: 'bars' }, sorted.map((v) =>
          barRow({
            label: `${LAUNCHER_NAMES[v.launcher] || v.launcher} ${v.version}`,
            badges: [el('span', { className: `badge ${v.channel === 'beta' ? 'warn' : 'off'}`, textContent: CHANNEL_NAMES[v.channel] || v.channel })],
            value: v.count,
            total,
            fill: v.launcher === 'rust' ? 'fill-green' : 'fill-sky',
          }),
        ))
      : el('p', { className: 'empty-inline', textContent: 'Aucune version pour l\'instant.' }),
  ]);
}

function lxOsCard(list) {
  const total = list.reduce((s, x) => s + x.count, 0);
  const sorted = [...list].sort((a, b) => b.count - a.count);
  return card('Systèmes', 'Système d\'exploitation et architecture.', [
    sorted.length
      ? el('div', { className: 'bars' }, sorted.map((x) =>
          barRow({ label: `${OS_NAMES[x.os] || x.os}`, badges: [el('span', { className: 'badge off', textContent: x.arch || '?' })], value: x.count, total, fill: 'fill-mint' }),
        ))
      : el('p', { className: 'empty-inline', textContent: 'Aucune donnée.' }),
  ]);
}

function lxProbeCard(probe) {
  const total = probe.ok + probe.fail;
  const r = 52;
  const c = 2 * Math.PI * r;
  const okLen = total ? (probe.ok / total) * c : 0;
  const gap = probe.ok && probe.fail ? 3 : 0;
  const donut = svg('svg', { class: 'donut', viewBox: '0 0 132 132', role: 'img', 'aria-label': `${probe.ok} OK, ${probe.fail} en échec` }, [
    svg('circle', { class: 'track', cx: 66, cy: 66, r, fill: 'none', 'stroke-width': 14 }),
    ...(total
      ? [
          svg('circle', { class: 'seg-ok', cx: 66, cy: 66, r, fill: 'none', 'stroke-width': 14, 'stroke-dasharray': `${Math.max(0, okLen - gap)} ${c}`, transform: 'rotate(-90 66 66)', 'stroke-linecap': 'butt' }),
          svg('circle', { class: 'seg-fail', cx: 66, cy: 66, r, fill: 'none', 'stroke-width': 14, 'stroke-dasharray': `${Math.max(0, c - okLen - gap)} ${c}`, 'stroke-dashoffset': -okLen, transform: 'rotate(-90 66 66)' }),
        ]
      : []),
    svg('text', { class: 'big', x: 66, y: 68, 'text-anchor': 'middle' }, [total ? pct(probe.ok, total) : '-']),
    svg('text', { class: 'lbl', x: 66, y: 86, 'text-anchor': 'middle' }, ['OK']),
  ]);
  const reasons = [...(probe.reasons || [])].sort((a, b) => b.count - a.count);
  return card('Test de compatibilité', 'Dernier test du nouveau launcher fait en silence par chaque installation Electron.', [
    el('div', { className: 'donut-row' }, [
      donut,
      el('div', { className: 'donut-facts' }, [
        el('span', {}, [el('i', { className: 'sw sw-green' }), el('b', { textContent: num(probe.ok) }), 'compatibles']),
        el('span', {}, [el('i', { className: 'sw sw-red' }), el('b', { textContent: num(probe.fail) }), 'en échec']),
        el('span', { className: 'hint', textContent: `${num(total)} installation(s) testée(s)` }),
      ]),
    ]),
    reasons.length
      ? el('div', { className: 'reasons' }, [
          el('strong', { className: 'small', textContent: 'Raisons des échecs' }),
          ...reasons.map((x) => {
            const players = x.players || [];
            const shown = players.slice(0, 12);
            return el('div', { className: 'reason' }, [
              el('div', { className: 'reason-head' }, [el('span', { className: 'mono', textContent: x.reason || '(sans raison)' }), el('span', { className: 'badge bad', textContent: num(x.count) })]),
              players.length
                ? el('div', { className: 'chips' }, [
                    ...shown.map((p) => el('span', { textContent: p })),
                    ...(players.length > shown.length ? [el('span', { textContent: `+${players.length - shown.length}` })] : []),
                  ])
                : el('span', { className: 'hint', textContent: 'Joueurs non connectés' }),
            ]);
          }),
        ])
      : el('p', { className: 'hint', textContent: probe.fail ? '' : 'Aucun échec.' }),
  ]);
}

function lxFunnelCard(m) {
  const base = Math.max(m.electron || 0, m.probedOk || 0, m.migrated || 0, 1);
  const step = (label, value, fill, of, ofLabel) => {
    const track = el('div', { className: 'bar-track' }, [el('i', { className: fill })]);
    track.firstChild.style.width = `${Math.max(1, ((value || 0) / base) * 100)}%`;
    const share = of !== undefined ? pct(value || 0, of) : '';
    return el('div', { className: 'funnel-step', tabIndex: 0, dataset: { tip: `${label} : ${num(value)}${share !== '' ? ` (${share} ${ofLabel})` : ''}` } }, [
      el('div', { className: 'bar-label', textContent: label }),
      el('div', { className: 'bar-value' }, [num(value), ...(share !== '' ? [el('small', { textContent: share })] : [])]),
      track,
    ]);
  };
  const reasons = [...(m.reasons || [])].sort((a, b) => b.count - a.count);
  return card('Transfert vers le nouveau launcher', 'Installations Electron → test OK → transférées. Les retours arrière et échecs sont comptés à part.', [
    el('div', { className: 'funnel' }, [
      step('Electron (éligibles)', m.electron, 'fill-sky'),
      step('Test de compatibilité OK', m.probedOk, 'fill-mint', m.electron, 'des éligibles'),
      step('Transférées', m.migrated, 'fill-green', m.probedOk, 'des testées OK'),
      el('div', { className: 'funnel-split' }, [
        step('Retour arrière', m.rolledBack, 'fill-amber'),
        step('Échecs', m.failed, 'fill-red'),
      ]),
    ]),
    ...(reasons.length
      ? [
          el('div', { className: 'reasons' }, [
            el('strong', { className: 'small', textContent: 'Raisons des échecs et retours arrière' }),
            ...reasons.map((x) => el('div', { className: 'reason-head' }, [el('span', { className: 'mono', textContent: x.reason || '(sans raison)' }), el('span', { className: 'badge warn', textContent: num(x.count) })])),
          ]),
        ]
      : []),
  ]);
}

function lxDurationsCard(dur) {
  const item = (label, value) => el('div', { className: 'dur' }, [el('span', { textContent: label }), el('strong', { textContent: fmtMs(value) })]);
  return card('Durées', 'Démarrage du launcher et préparation du jeu (de JOUER jusqu\'au lancement de Minecraft).', [
    el('div', { className: 'dur-grid' }, [
      item('Démarrage · moyenne', dur.startupMsAvg),
      item('Démarrage · 90 %', dur.startupMsP90),
      item('Préparation · moyenne', dur.prepMsAvg),
      item('Préparation · 90 %', dur.prepMsP90),
    ]),
    el('p', { className: 'hint', textContent: '« 90 % » : 9 lancements sur 10 sont plus rapides que cette durée.' }),
  ]);
}

function lxErrorsCard(errors) {
  return card('Erreurs fréquentes', '30 derniers jours, les 20 plus fréquentes.', [
    errors.length
      ? el('table', { className: 'files' }, [
          el('thead', {}, [el('tr', {}, ['Code', 'Nombre', 'Dernier message', 'Dernière fois'].map((t) => el('th', { textContent: t })))]),
          labeled(el('tbody', {}, errors.map((e) =>
            el('tr', {}, [
              el('td', {}, [el('span', { className: 'mono', textContent: e.code })]),
              el('td', {}, [el('span', { className: 'badge bad', textContent: num(e.count) })]),
              el('td', { className: 'muted', textContent: e.lastMessage || '-' }),
              el('td', { className: 'nowrap', textContent: ago(e.lastAt), title: when(e.lastAt) }),
            ]),
          ))),
        ])
      : el('p', { className: 'empty-inline', textContent: 'Aucune erreur dans les 30 derniers jours.' }),
  ]);
}
// Rows built before the table is in the page: label them right away (the observer only watches existing tables).
function labeled(tbody) {
  queueMicrotask(() => labelTable(tbody));
  return tbody;
}

function lxInstallsCard() {
  const installs = lx.data.installs || [];
  const options = (key, names, label) => {
    const values = [...new Set(installs.map((i) => i[key]).filter(Boolean))].sort();
    const select = el('select', { ariaLabel: label }, [
      el('option', { value: '', textContent: label }),
      ...values.map((v) => el('option', { value: v, textContent: names[v] || v, selected: lx.filter[key] === v })),
    ]);
    select.onchange = () => {
      lx.filter[key] = select.value;
      lx.shown = 50;
      renderInstallRows();
    };
    return select;
  };
  const search = el('input', { placeholder: 'Rechercher (joueur, version, ID...)', value: lx.filter.q, ariaLabel: 'Rechercher une installation', type: 'search' });
  search.oninput = () => {
    lx.filter.q = search.value;
    lx.shown = 50;
    renderInstallRows();
  };
  const body = card('Installations', 'Les 300 installations vues le plus récemment. L\'ID est le début d\'un identifiant anonyme.', [
    el('div', { className: 'lx-filters' }, [
      el('label', { className: 'search' }, [icon('search'), search]),
      options('launcher', LAUNCHER_NAMES, 'Type'),
      options('channel', CHANNEL_NAMES, 'Canal'),
      options('os', OS_NAMES, 'Système'),
    ]),
    el('p', { className: 'hint', id: 'lx-installs-count' }),
    el('table', { className: 'files dense' }, [
      el('thead', {}, [el('tr', {}, ['Installation', 'Joueur', 'Launcher', 'Système', 'Vu', 'Test', 'Transfert'].map((t) => el('th', { textContent: t })))]),
      el('tbody', { id: 'lx-installs' }),
    ]),
    el('p', { className: 'empty-inline', id: 'lx-installs-empty', hidden: true, textContent: 'Aucune installation ne correspond aux filtres.' }),
    el('div', { className: 'lx-more' }, [el('button', { className: 'ghost small', id: 'btn-lx-more', textContent: 'Afficher plus', onclick: () => ((lx.shown += 100), renderInstallRows()) })]),
  ]);
  queueMicrotask(renderInstallRows);
  return body;
}

function renderInstallRows() {
  const tbody = $('lx-installs');
  if (!tbody) return;
  const { q, launcher, channel, os } = lx.filter;
  const needle = q.trim().toLowerCase();
  const list = (lx.data.installs || []).filter((i) =>
    (!launcher || i.launcher === launcher) &&
    (!channel || i.channel === channel) &&
    (!os || i.os === os) &&
    (!needle || [i.id, i.player, i.version, i.osVersion, i.arch, i.probe?.reason, i.migration?.reason].some((v) => v && String(v).toLowerCase().includes(needle))),
  );
  $('lx-installs-count').textContent = `${num(list.length)} installation(s)`;
  $('lx-installs-empty').hidden = list.length > 0;
  $('btn-lx-more').hidden = list.length <= lx.shown;
  tbody.replaceChildren(
    ...list.slice(0, lx.shown).map((i) => {
      const probe = i.probe
        ? el('span', { className: `badge ${i.probe.ok ? 'on' : 'bad'}`, textContent: i.probe.ok ? 'OK' : 'Échec', title: [i.probe.target && `v${i.probe.target}`, i.probe.reason].filter(Boolean).join(' · ') })
        : el('span', { className: 'hint', textContent: '-' });
      const mig = i.migration
        ? el('span', {
            className: `badge ${i.migration.outcome === 'success' ? 'on' : i.migration.outcome === 'rolled_back' ? 'warn' : 'bad'}`,
            textContent: OUTCOME_NAMES[i.migration.outcome] || i.migration.outcome,
            title: [i.migration.target && `v${i.migration.target}`, i.migration.step, i.migration.reason].filter(Boolean).join(' · '),
          })
        : el('span', { className: 'hint', textContent: '-' });
      const reason = (i.probe && !i.probe.ok && i.probe.reason) || (i.migration && i.migration.outcome !== 'success' && i.migration.reason);
      return el('tr', {}, [
        el('td', {}, [el('span', { className: 'mono', textContent: i.id })]),
        el('td', { textContent: i.player || '-' }),
        el('td', {}, [
          el('span', { className: `badge ${i.launcher === 'rust' ? 'on' : 'sky'}`, textContent: `${LAUNCHER_NAMES[i.launcher] || i.launcher} ${i.version}` }),
          ...(i.channel === 'beta' ? [document.createTextNode(' '), el('span', { className: 'badge warn', textContent: 'Bêta' })] : []),
        ]),
        el('td', { className: 'muted', textContent: `${OS_NAMES[i.os] || i.os} ${i.osVersion || ''} · ${i.arch || '?'}`.trim() }),
        el('td', { className: 'nowrap', textContent: ago(i.lastSeen), title: when(i.lastSeen) }),
        el('td', {}, [probe, ...(reason && i.probe && !i.probe.ok ? [el('small', { className: 'hint mono', textContent: ` ${i.probe.reason}` })] : [])]),
        el('td', {}, [mig, ...(reason && i.migration && i.migration.outcome !== 'success' && i.migration.reason ? [el('small', { className: 'hint mono', textContent: ` ${i.migration.reason}` })] : [])]),
      ]);
    }),
  );
  labelTable(tbody);
}

// ---------- Start ----------

// Signed in already? Asked first so a signed-out visit does not log a 401 in the console.
fetch('/api/session')
  .then((res) => res.json())
  .then((session) => (session.loggedIn ? showApp() : showLogin()))
  .catch(showLogin);
