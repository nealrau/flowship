// The extension's service worker: the MCP server (src/mcp.js) with the browser
// tools (src/tools.js), joined to FlowShip by the native messaging link
// (src/link.js). All of the extension's logic is in this package.

import { ALARM, createLink } from './src/link.js';
import { createServer } from './src/mcp.js';
import { createTools } from './src/tools.js';

const manifest = chrome.runtime.getManifest();
const server = createServer({ name: 'flowship-chrome', title: 'FlowShip for Chrome', version: manifest.version, tools: createTools({ chrome }) });
const link = createLink({ chrome, server });

link.start();
chrome.runtime.onStartup.addListener(() => link.ensure(true));
chrome.runtime.onInstalled.addListener(() => link.ensure(true));
// A worker that was put to sleep wakes here and reconnects.
chrome.alarms.create(ALARM, { periodInMinutes: 1 });
chrome.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === ALARM) link.ensure();
});

// The popup asks how the link is doing, and can ask for a new try.
chrome.runtime.onMessage.addListener((message, sender, respond) => {
  if (sender.id !== chrome.runtime.id || !message) return false;
  if (message.type === 'status') respond(link.status());
  else if (message.type === 'connect') {
    link.ensure(true);
    respond(link.status());
  } else return false;
  return false;
});
