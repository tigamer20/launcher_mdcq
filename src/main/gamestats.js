// Stats for the admin website ("Stats" tab): reads the game's output while it runs and sends the deaths and
// advancements of the player to the website. No mod needed: the game writes its chat in its log ("[CHAT] ...").
// Only counted on the server of the launcher, not in singleplayer or on another server.
// The messages are in the language of the player's game: English and French are recognized.
// Never blocks or breaks the game: any error is ignored.

const ADVANCEMENT = /^(?:has made the advancement|has completed the challenge|has reached the goal|a obtenu le progrès|a relevé le défi|a atteint l'objectif) \[(.+)\]$/;
const NOT_DEATH = /^(?:joined the game|left the game|a rejoint la partie|a quitté la partie)/;
const DEATH = new RegExp(
  '^(?:' +
    [
      // English
      'was ', 'died', 'drowned', 'blew up', 'burned', 'fell ', 'hit the ground', 'experienced kinetic energy',
      'froze to death', 'starved to death', 'suffocated', 'withered away', 'went up in flames', 'went off with a bang',
      'walked into', 'tried to swim in lava', 'discovered the floor was lava', "didn't want to live", 'left the confines',
      // French
      'est mort', 'a été ', "s'est noyé", 'a explosé', 'a brûlé', 'a péri', 'est tombé', 'a fait une chute',
      "s'est écrasé", 'a heurté', 'a percuté', 'a suffoqué', "s'est desséché", "s'est flétri", 'a gelé',
      'a essayé de nager', 'a découvert que le sol', 'a quitté les limites', 'a succombé', "n'a pas voulu vivre",
    ]
      .map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
      .join('|') +
    ')',
);

/** What a chat line says about `name`: { death: cause } or { advancement: title } or null. */
function parse(message, name) {
  const text = message.replace(/§./g, '').trim();
  if (!text.startsWith(`${name} `)) return null; // player chat starts with "<Name>", so it can't pretend
  const rest = text.slice(name.length + 1);
  const advancement = rest.match(ADVANCEMENT);
  if (advancement) return { advancement: advancement[1] };
  if (NOT_DEATH.test(rest) || !DEATH.test(rest)) return null;
  // "was slain by Zombie using [Sword]" -> "was slain by Zombie"
  return { death: rest.replace(/ (?:using|avec|à l'aide de) .*$/, '').slice(0, 120) };
}

/**
 * Follows a running game. send(report) is called with { deaths: [], advancements: [] } a minute after something
 * happens and when the game closes. keepAlive() every 5 minutes while the game runs (the website stays awake).
 */
function watch(child, { name, serverHost, send, keepAlive }) {
  let onServer = false;
  let buffer = '';
  let queue = { deaths: [], advancements: [] };
  let timer = null;

  const flush = () => {
    clearTimeout(timer);
    timer = null;
    if (!queue.deaths.length && !queue.advancements.length) return;
    const report = queue;
    queue = { deaths: [], advancements: [] };
    Promise.resolve(send(report)).catch(() => {});
  };

  const line = (text) => {
    const connecting = text.match(/Connecting to ([^,\s]+), ?\d+/);
    if (connecting) onServer = Boolean(serverHost) && connecting[1].toLowerCase() === String(serverHost).toLowerCase();
    if (/Starting integrated minecraft server/.test(text)) onServer = false;
    const chat = onServer && text.match(/\[CHAT\] (.*)$/);
    if (!chat) return;
    const found = parse(chat[1], name);
    if (!found) return;
    if (found.death) queue.deaths.push(found.death);
    if (found.advancement) queue.advancements.push(found.advancement);
    if (!timer) timer = setTimeout(flush, 60_000);
  };

  const onData = (chunk) => {
    buffer += chunk.toString('utf8');
    if (buffer.length > 1_000_000) buffer = buffer.slice(-100_000);
    const lines = buffer.split(/\r?\n/);
    buffer = lines.pop();
    for (const text of lines) {
      try {
        line(text);
      } catch {
        // never breaks the game
      }
    }
  };

  child.stdout?.on('data', onData);
  const alive = setInterval(() => Promise.resolve(keepAlive?.()).catch(() => {}), 5 * 60_000);
  child.on('exit', () => {
    clearInterval(alive);
    flush();
  });
}

module.exports = { watch, parse };
