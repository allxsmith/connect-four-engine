// The extension's options page: settings in chrome.storage.sync, game logs
// in chrome.storage.local (see content.js).
const DEFAULTS = {
  allowAuto: false,
  startMode: 'suggest',
  thinkSeconds: 3,
  ruleOverride: '',
  keepLogs: true,
  approvedOpponents: '',
  autoPauseSeconds: 1,
  reviewSeconds: 0.5,
  ponder: true,
};
const LOG_KEY = 'c4bgaLogs';

const $ = (id) => document.getElementById(id);

async function load() {
  const s = await chrome.storage.sync.get(DEFAULTS);
  $('allowAuto').checked = !!s.allowAuto;
  $('startMode').value = s.startMode;
  $('thinkSeconds').value = s.thinkSeconds;
  $('autoPauseSeconds').value = s.autoPauseSeconds;
  $('reviewSeconds').value = s.reviewSeconds;
  $('ponder').checked = s.ponder !== false;
  $('ruleOverride').value = s.ruleOverride;
  $('keepLogs').checked = !!s.keepLogs;
  $('approvedOpponents').value = s.approvedOpponents || '';
  countApproved();
  await countLogs();
}

async function countLogs() {
  const { [LOG_KEY]: logs = [] } = await chrome.storage.local.get(LOG_KEY);
  $('logCount').textContent = logs.length
    ? `${logs.length} game${logs.length === 1 ? '' : 's'} logged.`
    : 'No games logged yet.';
}

function countApproved() {
  const n = globalThis.C4BGA.parseApproved($('approvedOpponents').value).length;
  $('approvedCount').textContent = n
    ? `${n} name${n === 1 ? '' : 's'} on the list.`
    : 'No names: the helper stays off in rated games.';
}

async function save() {
  const secs = Math.min(
    60,
    Math.max(0.2, Number($('thinkSeconds').value) || DEFAULTS.thinkSeconds)
  );
  const review = Math.min(
    10,
    Math.max(0.1, Number($('reviewSeconds').value) || DEFAULTS.reviewSeconds)
  );
  const pause = $('autoPauseSeconds').value.trim();
  const pauseSecs =
    pause === ''
      ? DEFAULTS.autoPauseSeconds
      : Math.min(10, Math.max(0, Number(pause) || 0));
  await chrome.storage.sync.set({
    allowAuto: $('allowAuto').checked,
    startMode: $('startMode').value,
    thinkSeconds: secs,
    autoPauseSeconds: pauseSecs,
    reviewSeconds: review,
    ponder: $('ponder').checked,
    ruleOverride: $('ruleOverride').value,
    keepLogs: $('keepLogs').checked,
    approvedOpponents: $('approvedOpponents').value,
  });
  $('saved').textContent = 'Saved.';
}

for (const id of [
  'allowAuto',
  'startMode',
  'thinkSeconds',
  'autoPauseSeconds',
  'reviewSeconds',
  'ponder',
  'ruleOverride',
  'keepLogs',
  'approvedOpponents',
]) {
  $(id).addEventListener('change', save);
}
let typing = null;
$('approvedOpponents').addEventListener('input', () => {
  countApproved();
  clearTimeout(typing);
  typing = setTimeout(save, 600);
});

$('download').addEventListener('click', async () => {
  const { [LOG_KEY]: logs = [] } = await chrome.storage.local.get(LOG_KEY);
  const blob = new Blob([JSON.stringify(logs, null, 2)], {
    type: 'application/json',
  });
  const a = document.createElement('a');
  a.href = URL.createObjectURL(blob);
  a.download = `c4-bga-logs-${new Date().toISOString().slice(0, 10)}.json`;
  a.click();
  URL.revokeObjectURL(a.href);
});

$('clear').addEventListener('click', async () => {
  await chrome.storage.local.remove(LOG_KEY);
  await countLogs();
});

load();
