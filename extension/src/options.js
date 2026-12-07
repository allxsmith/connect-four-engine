// The extension's options page: settings in chrome.storage.sync, game logs
// in chrome.storage.local (see content.js).
const DEFAULTS = {
  allowAuto: false,
  startMode: 'suggest',
  thinkSeconds: 3,
  ruleOverride: '',
  keepLogs: true,
};
const LOG_KEY = 'c4bgaLogs';

const $ = (id) => document.getElementById(id);

async function load() {
  const s = await chrome.storage.sync.get(DEFAULTS);
  $('allowAuto').checked = !!s.allowAuto;
  $('startMode').value = s.startMode;
  $('thinkSeconds').value = s.thinkSeconds;
  $('ruleOverride').value = s.ruleOverride;
  $('keepLogs').checked = !!s.keepLogs;
  await countLogs();
}

async function countLogs() {
  const { [LOG_KEY]: logs = [] } = await chrome.storage.local.get(LOG_KEY);
  $('logCount').textContent = logs.length
    ? `${logs.length} game${logs.length === 1 ? '' : 's'} logged.`
    : 'No games logged yet.';
}

async function save() {
  const secs = Math.min(
    60,
    Math.max(0.2, Number($('thinkSeconds').value) || DEFAULTS.thinkSeconds)
  );
  await chrome.storage.sync.set({
    allowAuto: $('allowAuto').checked,
    startMode: $('startMode').value,
    thinkSeconds: secs,
    ruleOverride: $('ruleOverride').value,
    keepLogs: $('keepLogs').checked,
  });
  $('saved').textContent = 'Saved.';
}

for (const id of [
  'allowAuto',
  'startMode',
  'thinkSeconds',
  'ruleOverride',
  'keepLogs',
]) {
  $(id).addEventListener('change', save);
}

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
