// The browser tools Flow gets when this extension is connected. Each one works
// in a tab by id, never brings Chrome forward on its own (Ghost mode), and
// reads or changes only what the person's Flow task asks for. `chrome` is
// passed in, so the tests can stand in for it.

import { ok, problem } from './mcp.js';
import { flowPage } from './page.js';

const MAX_TABS = 200;
const SETTLE_LIMIT_MS = 4000;

const tabProp = { type: 'integer', minimum: 0, description: 'A tab id from tabs. Leave it out for the tab you used last, or the one in front.' };
const elementProp = { type: 'string', minLength: 1, maxLength: 100, description: 'An element id from your latest read, such as "e3-12".' };

/** Only plain web addresses: http or https, a host, no spaces, no sign-in details in the address. */
export function checkedUrl(raw) {
  if (typeof raw !== 'string') return null;
  const text = raw.trim();
  if (!text || text.length > 2048 || /[\s\u0000-\u001f]/.test(text)) return null;
  let url;
  try {
    url = new URL(text);
  } catch {
    return null;
  }
  if (url.protocol !== 'https:' && url.protocol !== 'http:') return null;
  if (!url.hostname || url.username || url.password) return null;
  return url.href;
}

/** The host of an address, for FlowShip to know which site a tab is on. */
export function hostOf(raw) {
  try {
    return new URL(raw).hostname;
  } catch {
    return '';
  }
}

/** An address without its query and fragment (they can hold reset links and tokens): origin and path, with a mark when something was cut. */
export function shortUrl(raw) {
  try {
    const url = new URL(raw);
    if (url.protocol !== 'https:' && url.protocol !== 'http:') return `${url.protocol}//`;
    return `${url.origin}${url.pathname}${url.search || url.hash ? '?\u2026' : ''}`;
  } catch {
    return '';
  }
}

const tabLine = (t) => `[tab ${t.id}] ${t.title || '(no title)'}${t.url ? ` - ${t.url}` : ''}${t.active ? ' (in front)' : ''}${t.flow ? ' (opened by Flow)' : ''}`;

// Properties the app adds to a call: Ghost mode, in which Flow never acts in the tab the person is looking at.
const ghostProp = { type: 'boolean', description: 'Set by FlowShip in Ghost mode. Flow then never acts in the tab the user has in front.' };

export function createTools({ chrome, wait = (ms) => new Promise((r) => setTimeout(r, ms)), page = flowPage }) {
  // Tabs Flow opened in this run, and the tab it used last.
  const flowTabs = new Set();
  let lastTab = null;

  async function pickTab(args) {
    if (args.tab !== undefined) return chrome.tabs.get(args.tab);
    if (lastTab !== null) {
      try {
        return await chrome.tabs.get(lastTab);
      } catch {
        lastTab = null;
      }
    }
    const [front] = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
    if (front) return front;
    const [any] = await chrome.tabs.query({});
    return any;
  }

  /**
   * In Ghost mode Flow never acts in the tab the person has in front in the window Chrome has focused:
   * their keystrokes would land in Flow's field, and a scroll or a click would move what they read.
   * Flow works in a tab of its own, or one that is not in front. Returns a problem to hand back, or null.
   */
  async function ghostGuard(tab, args) {
    if (args.ghost !== true || !tab || !tab.active) return null;
    let focused = true;
    try {
      const win = await chrome.windows.get(tab.windowId);
      focused = win.focused !== false;
    } catch {
      /* unknown: treat the window as the one in front */
    }
    if (!focused) return null;
    return problem(
      'user_tab',
      'The user is looking at this tab right now, so in Ghost mode Flow does not act in it. Wait a few seconds and try again, or open the page in a tab of your own with open and work there.',
    );
  }

  async function settle(tabId) {
    let waited = 0;
    while (waited < SETTLE_LIMIT_MS) {
      let tab;
      try {
        tab = await chrome.tabs.get(tabId);
      } catch {
        return;
      }
      if (tab.status !== 'loading') break;
      await wait(100);
      waited += 100;
    }
    await wait(150);
  }

  function reason(e) {
    const text = String((e && e.message) || e);
    if (/host permission|Cannot access contents|must request permission/i.test(text)) {
      return problem('permission_missing', 'Chrome has not given the extension access to this site. Ask the user to click the extension in Chrome\'s toolbar and choose "Allow on all sites".');
    }
    if (/chrome:\/\/|chrome-extension|extensions gallery|Chrome Web Store|devtools|cannot be scripted|about:/i.test(text)) {
      return problem('unsupported', 'Chrome does not let extensions work on this kind of page (browser pages and the Chrome Web Store).');
    }
    if (/No tab with id|Invalid tab/i.test(text)) return problem('not_found', 'That tab is gone. tabs lists the open ones.');
    return problem('internal_error', `The page did not answer: ${text}`);
  }

  /** Runs one page operation in a tab and turns the answer into a tool result or a thrown problem. */
  async function inPage(tab, op, args) {
    if (!tab) return { failed: problem('not_found', 'There is no tab to work in. Open one with open.') };
    lastTab = tab.id;
    let injected;
    try {
      injected = await chrome.scripting.executeScript({ target: { tabId: tab.id }, func: page, args: [op, args] });
    } catch (e) {
      return { failed: reason(e) };
    }
    const result = injected && injected[0] && injected[0].result;
    if (!result) return { failed: problem('internal_error', 'The page gave no answer. It may have been closed or may still be loading.') };
    if (result.ok === false) return { failed: problem(result.code || 'internal_error', result.message || 'The page could not do that.') };
    return { result };
  }

  async function after(tab, message, extra = {}) {
    await settle(tab.id);
    let now = tab;
    try {
      now = await chrome.tabs.get(tab.id);
    } catch {
      /* the tab closed */
    }
    const shown = shortUrl(now.url || '');
    const where = now.title || shown ? ` The tab now shows "${now.title || ''}"${shown ? ` (${shown})` : ''}.` : '';
    return ok(message + where, { tab: tab.id, title: now.title || '', url: shown, ...extra });
  }

  const tools = [
    {
      name: 'tabs',
      title: 'List tabs',
      description: 'Lists the open Chrome tabs in every window: id, title, address (without its query), which is in front, and which Flow opened. Needs the extension to be allowed on websites to show titles and addresses.',
      inputSchema: { type: 'object', properties: {}, additionalProperties: false },
      annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false },
      async run() {
        const all = (await chrome.tabs.query({})).slice(0, MAX_TABS);
        const tabs = all.map((t) => ({ id: t.id, window: t.windowId, title: t.title || '', url: shortUrl(t.url || ''), active: Boolean(t.active), flow: flowTabs.has(t.id) }));
        if (!tabs.length) return ok('Chrome has no open tabs.', { tabs });
        const blind = tabs.every((t) => !t.title && !t.url);
        const note = blind ? '\nChrome shows no titles or addresses: the extension is not allowed on websites yet. Ask the user to click the extension in the toolbar and choose "Allow on all sites".' : '';
        return ok(`${tabs.length} tab${tabs.length === 1 ? '' : 's'}:\n${tabs.map(tabLine).join('\n')}${note}`, { tabs });
      },
    },
    {
      name: 'read',
      title: 'Read a page',
      description: 'Reads a tab as text: headings as #, paragraphs, and every control as [e3-12] button "Save", with its value and state. Password fields never show a value. Ids last until the page changes or is read again. Works in the background; the tab does not come forward.',
      inputSchema: { type: 'object', properties: { tab: tabProp, more: { type: 'boolean', description: 'Read a longer part of a long page.' } }, additionalProperties: false },
      annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false },
      async run(args) {
        const tab = await pickTab(args);
        const { result, failed } = await inPage(tab, 'read', { maxChars: args.more ? 30000 : 9000 });
        if (failed) return failed;
        const head = `Chrome tab ${tab.id}, "${result.title}" (${shortUrl(result.url)}). ${result.lines.length} lines, ${result.controls} controls.`;
        const tail = (result.more ? '\nThe page has more. Read again with more: true, or scroll.' : '') + (result.hidden ? `\n${result.hidden} piece${result.hidden === 1 ? '' : 's'} of text on the page the user cannot see (hidden, see-through, or off the page) were left out.` : '');
        return ok(`${head}\n${result.lines.join('\n')}${tail}`, { tab: tab.id, title: result.title, url: shortUrl(result.url), host: hostOf(result.url), lines: result.lines, links: result.links || [], more: result.more, hidden: result.hidden || 0 });
      },
    },
    {
      name: 'describe',
      title: 'Describe a control',
      description: 'Says what one control is (its role, label, the text around it, whether it is a secret field, whether pressing it sends a form, and for a text field whether it holds text, the start of that text, and a mark of it), so FlowShip can decide whether to ask the user first. Changes nothing.',
      inputSchema: { type: 'object', properties: { tab: tabProp, element: elementProp }, required: ['element'], additionalProperties: false },
      annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false },
      async run(args) {
        const tab = await pickTab(args);
        const { result, failed } = await inPage(tab, 'describe', { element: args.element });
        if (failed) return failed;
        const { ok: _ok, ...info } = result;
        // Whether this is a tab Flow opened in this run: such a tab cannot hold a draft of the person's.
        return ok(`${info.role} "${info.label}"${info.secret ? ' (secret field)' : ''}`, { tab: tab.id, flowTab: flowTabs.has(tab.id), ...info });
      },
    },
    {
      name: 'click',
      title: 'Press a control',
      description: 'Presses a link, button, checkbox, tab, or other control by id, then says what the tab shows. Does not bring Chrome forward.',
      inputSchema: { type: 'object', properties: { tab: tabProp, element: elementProp, ghost: ghostProp }, required: ['element'], additionalProperties: false },
      annotations: { readOnlyHint: false, destructiveHint: true, idempotentHint: false, openWorldHint: true },
      async run(args) {
        const tab = await pickTab(args);
        const refused = await ghostGuard(tab, args);
        if (refused) return refused;
        const { result, failed } = await inPage(tab, 'click', { element: args.element });
        if (failed) return failed;
        return after(tab, result.message);
      },
    },
    {
      name: 'type',
      title: 'Type into a field',
      description: 'Sets a text field (by id, or the focused one) to the text, replacing what it held, or adds to it with append. Optionally presses Return or Tab after. Never types into password or other secret fields.',
      inputSchema: {
        type: 'object',
        properties: {
          tab: tabProp,
          element: { ...elementProp, description: 'A text field id from your latest read. Leave it out for the focused field.' },
          text: { type: 'string', minLength: 1, maxLength: 20000 },
          then: { type: 'string', enum: ['return', 'tab'], description: 'A key to press after typing.' },
          append: { type: 'boolean', description: 'Add to what the field holds instead of replacing it.' },
          expect: { type: 'string', maxLength: 40, description: 'Set by FlowShip: the mark describe gave for what the field held. When the field holds something else by now, nothing is typed.' },
          ghost: ghostProp,
        },
        required: ['text'],
        additionalProperties: false,
      },
      annotations: { readOnlyHint: false, destructiveHint: true, idempotentHint: false, openWorldHint: true },
      async run(args) {
        const tab = await pickTab(args);
        const refused = await ghostGuard(tab, args);
        if (refused) return refused;
        const { result, failed } = await inPage(tab, 'type', { element: args.element, text: args.text, then: args.then, append: args.append === true, expect: args.expect });
        if (failed) return failed;
        return after(tab, result.message, { field: result.field, heldMark: result.heldMark });
      },
    },
    {
      name: 'choose',
      title: 'Choose an option',
      description: 'Chooses an option by its words in a pop-up menu or in a dropdown the page builds itself (it opens it and presses the option), sets a checkbox or radio button with true or false, or picks an option, menu item, or tab.',
      inputSchema: { type: 'object', properties: { tab: tabProp, element: elementProp, value: { type: 'string', minLength: 1, maxLength: 500 }, ghost: ghostProp }, required: ['element', 'value'], additionalProperties: false },
      annotations: { readOnlyHint: false, destructiveHint: true, idempotentHint: true, openWorldHint: true },
      async run(args) {
        const tab = await pickTab(args);
        const refused = await ghostGuard(tab, args);
        if (refused) return refused;
        // A page's own dropdown takes a few steps: it opens, the page draws its list, then the option is pressed.
        let step;
        for (let round = 0; ; round += 1) {
          const { result, failed } = await inPage(tab, 'choose', { element: args.element, value: args.value, step });
          if (failed) return failed;
          if (!result.pending || round >= 4) return after(tab, result.message);
          step = result.next;
          await wait(150);
        }
      },
    },
    {
      name: 'scroll',
      title: 'Scroll a page',
      description: 'Scrolls a page, or an element by id, up, down, left, or right. Does not bring Chrome forward.',
      inputSchema: {
        type: 'object',
        properties: { tab: tabProp, direction: { type: 'string', enum: ['up', 'down', 'left', 'right'] }, element: { ...elementProp, description: 'A scrolling element; leave it out for the page.' }, amount: { type: 'integer', minimum: 1, maximum: 50 }, ghost: ghostProp },
        required: ['direction'],
        additionalProperties: false,
      },
      annotations: { readOnlyHint: false, destructiveHint: false, idempotentHint: false, openWorldHint: false },
      async run(args) {
        const tab = await pickTab(args);
        const refused = await ghostGuard(tab, args);
        if (refused) return refused;
        const { result, failed } = await inPage(tab, 'scroll', { direction: args.direction, element: args.element, amount: args.amount });
        if (failed) return failed;
        return ok(`${result.message} The page is ${result.scrollHeight} tall and shows from ${result.scrollY}.`, { tab: tab.id, scrollY: result.scrollY, scrollHeight: result.scrollHeight, innerHeight: result.innerHeight });
      },
    },
    {
      name: 'open',
      title: 'Open a page in a new tab',
      description: 'Opens a web address (http or https) in a new tab. By default the tab opens in the background and Chrome does not come forward. foreground: true brings the tab up, for when the person is watching.',
      inputSchema: { type: 'object', properties: { url: { type: 'string', minLength: 1, maxLength: 2048 }, foreground: { type: 'boolean', description: 'Bring the new tab and Chrome forward. Default false.' } }, required: ['url'], additionalProperties: false },
      annotations: { readOnlyHint: false, destructiveHint: false, idempotentHint: false, openWorldHint: true },
      async run(args) {
        const url = checkedUrl(args.url);
        if (!url) return problem('invalid_params', 'The address must start with https:// or http:// and name a website.');
        const foreground = args.foreground === true;
        let tab;
        const windows = await chrome.windows.getAll({ windowTypes: ['normal'] });
        if (windows.length === 0) {
          // No window at all: make one, without taking focus unless asked.
          const created = await chrome.windows.create({ url, focused: foreground });
          tab = created.tabs && created.tabs[0];
        } else {
          const target = windows.find((w) => w.focused) || windows[0];
          tab = await chrome.tabs.create({ url, active: foreground, windowId: target.id });
        }
        if (!tab) return problem('internal_error', 'Chrome did not open the tab.');
        flowTabs.add(tab.id);
        lastTab = tab.id;
        if (foreground && tab.windowId !== undefined) await chrome.windows.update(tab.windowId, { focused: true });
        return after(tab, `Opened ${url} in a ${foreground ? 'new' : 'background'} tab (tab ${tab.id}).`);
      },
    },
    {
      name: 'go',
      title: 'Go to a page or back',
      description: 'Takes a tab to a web address (http or https), or back, forward, or reload. Does not bring Chrome forward.',
      inputSchema: {
        type: 'object',
        properties: { tab: tabProp, url: { type: 'string', minLength: 1, maxLength: 2048 }, action: { type: 'string', enum: ['back', 'forward', 'reload'] }, ghost: ghostProp },
        additionalProperties: false,
      },
      annotations: { readOnlyHint: false, destructiveHint: false, idempotentHint: false, openWorldHint: true },
      async run(args) {
        if ((args.url === undefined) === (args.action === undefined)) return problem('invalid_params', 'Give either url or action.');
        const tab = await pickTab(args);
        if (!tab) return problem('not_found', 'There is no tab to work in. Open one with open.');
        const refused = await ghostGuard(tab, args);
        if (refused) return refused;
        lastTab = tab.id;
        try {
          if (args.url !== undefined) {
            const url = checkedUrl(args.url);
            if (!url) return problem('invalid_params', 'The address must start with https:// or http:// and name a website.');
            await chrome.tabs.update(tab.id, { url });
            return after(tab, `Went to ${url}.`);
          }
          if (args.action === 'back') await chrome.tabs.goBack(tab.id);
          else if (args.action === 'forward') await chrome.tabs.goForward(tab.id);
          else await chrome.tabs.reload(tab.id);
          return after(tab, `Did ${args.action}.`);
        } catch (e) {
          return problem('unsupported', `Chrome could not do that: ${(e && e.message) || e}`);
        }
      },
    },
    {
      name: 'close',
      title: 'Close a tab Flow opened',
      description: 'Closes a tab that Flow opened in this run. It never closes the person\'s own tabs.',
      inputSchema: { type: 'object', properties: { tab: { ...tabProp, description: 'A tab id that open returned.' }, ghost: ghostProp }, required: ['tab'], additionalProperties: false },
      annotations: { readOnlyHint: false, destructiveHint: true, idempotentHint: true, openWorldHint: false },
      async run(args) {
        if (!flowTabs.has(args.tab)) return problem('blocked', 'Flow only closes tabs it opened itself. That one is yours.');
        try {
          const refused = await ghostGuard(await chrome.tabs.get(args.tab), args);
          if (refused) return refused;
        } catch {
          return problem('not_found', 'That tab is already gone.');
        }
        try {
          await chrome.tabs.remove(args.tab);
        } catch (e) {
          return problem('not_found', 'That tab is already gone.');
        }
        flowTabs.delete(args.tab);
        if (lastTab === args.tab) lastTab = null;
        return ok(`Closed tab ${args.tab}.`, { tab: args.tab });
      },
    },
  ];
  return tools;
}
