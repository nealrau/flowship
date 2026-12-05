// The link to FlowShip: one Chrome native messaging port to the host program
// that ships inside FlowShip.app. The host relays each message to the app and
// back. While the port is open Chrome keeps this service worker running; when
// it closes (the app was not running, the host is not registered yet, Chrome
// restarted) the link tries again on a timer and on an alarm.
//
// The host tells the extension about the app with a notification,
// `flowship/link` with `params.state` of "connected" (FlowShip answered) or
// "waiting" (FlowShip is not running, so the host keeps trying).

export const HOST_NAME = 'io.github.nealrau.flowship';
export const ALARM = 'flowship-reconnect';

/** What the popup shows for each state. */
export const STATES = {
  idle: 'Not started.',
  connecting: 'Connecting to FlowShip.',
  waiting: 'FlowShip is not open. Open it and this connects by itself.',
  connected: 'Connected to FlowShip.',
  'host-missing': 'FlowShip has not set up Chrome yet. Open FlowShip, go to Settings, Other agents, and choose Connect Chrome.',
  closed: 'The connection closed. Trying again.',
};

export function createLink({ chrome, server, hostName = HOST_NAME, retryMs = 5000, maxRetryMs = 300000, setTimer = setTimeout, clearTimer = clearTimeout, now = Date.now, onState = () => {} }) {
  let port = null;
  let state = 'idle';
  let timer = null;
  let detail = '';
  // Each failed try doubles the wait (5 seconds, 10, 20, up to 5 minutes), so a FlowShip that is not
  // running does not keep a host and this worker awake. A connection resets it.
  let failures = 0;
  let nextTryAt = 0;

  const set = (next) => {
    if (next === state) return;
    state = next;
    onState(next);
  };

  function schedule() {
    if (timer !== null) return;
    const wait = Math.min(maxRetryMs, retryMs * 2 ** Math.min(failures, 16));
    failures += 1;
    nextTryAt = now() + wait;
    timer = setTimer(() => {
      timer = null;
      connect();
    }, wait);
  }

  function lost() {
    const reason = (chrome.runtime.lastError && chrome.runtime.lastError.message) || '';
    port = null;
    // Chrome says these when the host manifest is missing, or does not list this extension.
    set(/not found|forbidden|not exist|access to the specified native messaging host/i.test(reason) ? 'host-missing' : state === 'waiting' ? 'waiting' : 'closed');
    schedule();
  }

  async function onMessage(message) {
    if (message && typeof message === 'object' && typeof message.method === 'string' && message.method.startsWith('flowship/')) {
      if (message.method === 'flowship/link' && message.params) {
        // Why FlowShip is not answering, in the host's words (not open, or it does not know this extension).
        detail = typeof message.params.message === 'string' ? message.params.message : '';
        if (message.params.state === 'connected') failures = 0;
        set(message.params.state === 'connected' ? 'connected' : 'waiting');
      }
      return;
    }
    const answer = await server.handle(message);
    if (answer && port) {
      try {
        port.postMessage(answer);
      } catch {
        /* the port closed while the tool ran; the host will start a new one */
      }
    }
  }

  function connect() {
    if (port) return;
    set('connecting');
    try {
      port = chrome.runtime.connectNative(hostName);
    } catch {
      port = null;
      set('host-missing');
      schedule();
      return;
    }
    const mine = port;
    mine.onMessage.addListener((m) => {
      if (port === mine) void onMessage(m);
    });
    mine.onDisconnect.addListener(() => {
      if (port === mine) lost();
    });
  }

  return {
    /** Connects now, unless connected already. */
    start: connect,
    /** For the alarm, the start of Chrome, and the popup: connect if not connected. `force` skips the wait. */
    ensure(force = false) {
      if (!port && (force || now() >= nextTryAt)) {
        if (force) failures = 0;
        if (timer !== null) {
          clearTimer(timer);
          timer = null;
        }
        connect();
      }
    },
    /** Closes the port; the link stays down until `start` or `ensure`. */
    stop() {
      if (timer !== null) clearTimer(timer);
      timer = null;
      if (port) {
        const old = port;
        port = null;
        try {
          old.disconnect();
        } catch {
          /* already closed */
        }
      }
      set('idle');
    },
    status() {
      const text = state === 'waiting' && detail ? `${detail} This connects by itself when it can.` : STATES[state] || '';
      return { state, text, hostName };
    },
  };
}
