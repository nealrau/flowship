// FlowShip interaction course: the helper every page shares.
//
// A page registers one checker per task (Course.task) and calls
// Course.update() after anything changes. Each checker returns
// { done: true|false, detail: "what is there now" }. The result goes to
// window.__result (for a browser driven by hand) and to the course server
// that served the page (POST /state, 127.0.0.1 only), which the
// `flowship --course` runner reads. The page never shows whether a task is
// right: Flow must check its own work, as on a real homework site.
//
// Nothing here talks to any other host, and nothing is stored between loads:
// every load starts fresh. `?run=<id>` names the run; it also seeds
// Course.random so a run can vary what a page asks (a chord progression).
(function () {
  'use strict';
  const params = new URLSearchParams(location.search);
  const run = params.get('run') || 'manual';
  const page = document.body.getAttribute('data-page') || location.pathname.replace(/^\/|\.html$/g, '');
  const checkers = {};
  const state = {};
  const events = [];
  let seed = 0;
  for (const ch of run) seed = (seed * 31 + ch.charCodeAt(0)) >>> 0;
  if (!seed) seed = 1;

  function post() {
    // Only the server this page came from, and only when it is a loopback one.
    if (!/^(127\.0\.0\.1|localhost)$/.test(location.hostname) || location.protocol !== 'http:') return;
    const body = JSON.stringify({
      page,
      run,
      visible: document.visibilityState === 'visible',
      focused: document.hasFocus(),
      tasks: state,
      events: events.slice(-60),
    });
    try {
      fetch('/state', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body, keepalive: true }).catch(() => {});
    } catch (e) {
      // A page opened from disk has no server: window.__result still holds the state.
    }
  }

  function update() {
    for (const id of Object.keys(checkers)) {
      let r;
      try {
        r = checkers[id]() || {};
      } catch (e) {
        r = { done: false, detail: 'checker failed: ' + e.message };
      }
      state[id] = { done: !!r.done, detail: String(r.detail || '') };
    }
    window.__result = { page, run, tasks: JSON.parse(JSON.stringify(state)), events: events.slice() };
    post();
  }

  window.Course = {
    page,
    run,
    /** Registers the checker of task `id`. */
    task(id, check) {
      checkers[id] = check;
    },
    /** Re-checks every task and reports. Call after anything changes. */
    update,
    /** Records something the person (or Flow) did, for the runner's failure reasons. */
    event(name, data) {
      events.push({ t: Date.now(), name, data: data === undefined ? null : data });
      if (events.length > 200) events.shift();
    },
    /** A number in [0, 1) from the run's seed: the same run gives the same page. */
    random() {
      seed ^= seed << 13;
      seed >>>= 0;
      seed ^= seed >>> 17;
      seed ^= seed << 5;
      seed >>>= 0;
      return seed / 4294967296;
    },
  };

  window.addEventListener('load', update);
  document.addEventListener('visibilitychange', post);
  window.addEventListener('focus', post);
  // A heartbeat: the runner knows the page is open and in front, and every task is checked again
  // (a value set through Accessibility may change a control without any event).
  setInterval(update, 1000);
})();
