// The toolbar popup: how the link to FlowShip is doing, and the one choice the
// person makes here, letting the extension work on websites. Chrome only grants
// that when the person clicks, so the button lives here.

const ALL_SITES = { origins: ['<all_urls>'] };
const $ = (id) => document.getElementById(id);

async function refresh() {
  const status = await chrome.runtime.sendMessage({ type: 'status' }).catch(() => null);
  $('link').textContent = status ? status.text : 'The extension is starting. Open this again in a moment.';
  $('retry').hidden = !status || status.state === 'connected';
  const granted = await chrome.permissions.contains(ALL_SITES);
  $('sites').textContent = granted ? 'Allowed on all sites, so Flow can read and use the pages you ask it to.' : 'Not allowed on websites yet. Flow cannot read or use any page until you allow it.';
  $('allow').hidden = granted;
}

$('allow').addEventListener('click', async () => {
  await chrome.permissions.request(ALL_SITES);
  await refresh();
});
$('retry').addEventListener('click', async () => {
  await chrome.runtime.sendMessage({ type: 'connect' }).catch(() => null);
  setTimeout(refresh, 700);
});

void refresh();
