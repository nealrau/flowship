// A stand-in for Chrome's extension API: tabs, windows, scripting, and the
// native messaging port. It records everything the extension does, so a test
// can check that Ghost mode never raised a window or activated a tab.

import { page } from './fake-dom.js';

/** A fake native port: `receive` is what the host sends in; `sent` is what the extension sent out. */
export function fakePort() {
  const messageListeners = [];
  const disconnectListeners = [];
  return {
    sent: [],
    closed: false,
    postMessage(message) {
      if (this.closed) throw new Error('Attempting to use a disconnected port object');
      this.sent.push(message);
    },
    disconnect() {
      this.closed = true;
    },
    onMessage: { addListener: (f) => messageListeners.push(f) },
    onDisconnect: { addListener: (f) => disconnectListeners.push(f) },
    receive(message) {
      for (const f of messageListeners) f(message);
    },
    drop() {
      this.closed = true;
      for (const f of disconnectListeners) f();
    },
  };
}

/**
 * `tabs` is a list of `{id, windowId, title, url, active, status, dom}`; `dom` is a `page()` result
 * (or a function giving one). `allowed` false makes scripting fail like Chrome without site access.
 */
export function fakeChrome({ tabs = [], windows = [{ id: 1, focused: true }], allowed = true } = {}) {
  // Each fake Chrome is a fresh browser: the page script's element ids start over.
  delete globalThis.__flowshipPage;
  const log = [];
  const state = { tabs: tabs.map((t) => ({ status: 'complete', active: false, windowId: 1, ...t })), windows: windows.map((w) => ({ ...w })), nextId: 100 };
  const find = (id) => {
    const tab = state.tabs.find((t) => t.id === id);
    if (!tab) throw new Error(`No tab with id: ${id}.`);
    return tab;
  };
  const strip = ({ dom, ...tab }) => tab;
  const runtime = {
    lastError: undefined,
    ports: [],
    failConnect: null,
    getManifest: () => ({ version: '0.0.0-test' }),
    connectNative(name) {
      log.push(['connectNative', name]);
      if (runtime.failConnect) throw new Error(runtime.failConnect);
      const port = fakePort();
      port.name = name;
      runtime.ports.push(port);
      return port;
    },
  };
  const chrome = {
    log,
    state,
    runtime,
    windows: {
      async get(id) {
        const win = state.windows.find((w) => w.id === id);
        if (!win) throw new Error(`No window with id: ${id}.`);
        return { ...win };
      },
      async getAll() {
        return state.windows.map((w) => ({ ...w }));
      },
      async create({ url, focused }) {
        log.push(['windows.create', { url, focused }]);
        const id = state.nextId++;
        const win = { id: 900 + id, focused: Boolean(focused) };
        state.windows.push(win);
        const tab = { id, windowId: win.id, title: '', url, active: true, status: 'complete' };
        state.tabs.push(tab);
        return { ...win, tabs: [strip(tab)] };
      },
      async update(id, info) {
        log.push(['windows.update', id, info]);
        return { id, ...info };
      },
    },
    tabs: {
      async query(q) {
        let list = state.tabs;
        if (q.active) list = list.filter((t) => t.active);
        return list.map(strip);
      },
      async get(id) {
        return strip(find(id));
      },
      async create({ url, active, windowId }) {
        log.push(['tabs.create', { url, active, windowId }]);
        const tab = { id: state.nextId++, windowId, title: '', url, active: Boolean(active), status: 'complete' };
        state.tabs.push(tab);
        return strip(tab);
      },
      async update(id, info) {
        log.push(['tabs.update', id, info]);
        const tab = find(id);
        if (info.url) tab.url = info.url;
        if (info.active) tab.active = true;
        return strip(tab);
      },
      async remove(id) {
        log.push(['tabs.remove', id]);
        find(id);
        state.tabs = state.tabs.filter((t) => t.id !== id);
      },
      async goBack(id) {
        log.push(['tabs.goBack', id]);
      },
      async goForward(id) {
        log.push(['tabs.goForward', id]);
      },
      async reload(id) {
        log.push(['tabs.reload', id]);
      },
    },
    scripting: {
      /** Runs `func` as the page would: with that tab's document, window, and location as globals. */
      async executeScript({ target, func, args }) {
        log.push(['scripting.executeScript', target.tabId]);
        const tab = find(target.tabId);
        if (!allowed) throw new Error('Cannot access contents of the page. Extension manifest must request permission to access the respective host.');
        if (/^chrome:/.test(tab.url)) throw new Error('Cannot access a chrome:// URL');
        const dom = typeof tab.dom === 'function' ? tab.dom() : tab.dom;
        if (!dom) return [{ result: undefined }];
        const saved = { document: globalThis.document, window: globalThis.window, location: globalThis.location };
        Object.assign(globalThis, { document: dom.document, window: dom.window, location: dom.location });
        try {
          return [{ result: func(...args) }];
        } finally {
          for (const [k, v] of Object.entries(saved)) {
            if (v === undefined) delete globalThis[k];
            else globalThis[k] = v;
          }
        }
      },
    },
  };
  return chrome;
}

/** A tab whose page is `page(...)`. */
export function tabWith(id, options = {}, extra = {}) {
  const dom = page(options);
  return { id, windowId: 1, title: dom.document.title, url: dom.location.href, dom, ...extra };
}
