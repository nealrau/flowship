#!/usr/bin/env node
// Check 4.5 (idea 4): no approval path brings a FlowShip window forward.
//
// Approvals wait in the approval queue, a panel that never takes focus. The
// check reads every Rust file of the app (strings and comments masked, test
// items taken out, everything after a tests module still read) and the pages:
//
// 1. Every call that can bring a window forward or give it the keyboard is
//    on a list (CALLS below), by the function it is in, the exact call, and
//    how many times that function makes it. A call that is not listed, or a
//    second one in a listed function, fails until someone decides what it
//    is and lists it: one that takes the keyboard ("activates"), one that
//    shows a panel which cannot take it ("quiet"), or one that brings
//    another app forward in Watch mode ("other-app").
// 2. Following helpers: every function that reaches an "activates" call,
//    directly or through any chain of calls this check can place, is
//    "forward". No approval function may be forward or call one.
// 3. No page calls the window API (show, setFocus) itself.
//
// 4. The notch surface (notch.rs, platform/macos/notch.rs): making it,
//    showing it, placing it, and the pointer coming onto it or leaving it
//    reach nothing that takes the keyboard. Only the chat field's own
//    commands (`notch_typing`, `notch_ask`) may, and on the page only a click
//    into the field asks for it (components/notch/controller.ts `fieldDown`).
//
// It also checks that the queue window and the notch window are built as
// panels that never take focus, and that Ghost mode's see-and-act layer (`uia/`) never asks for
// Input Monitoring: a listen-only event tap or a request for listen access
// makes macOS show its own prompt over the user's app in the middle of a run
// that is meant to be invisible. Every event tap there must be active
// (`kCGEventTapOptionDefault`, 0), which needs Accessibility only.
//
// Before the real scan the check tests itself: seeded copies of the code,
// each with one of the mistakes it exists to find, must fail, and the code
// as it is must pass. `--list` prints every call found, for updating CALLS.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname as pathDirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const dirname = (p) => {
  const d = pathDirname(p);
  return d === '.' ? '' : d;
};

const root = join(pathDirname(fileURLToPath(import.meta.url)), '..');
const app = join(root, 'apps/desktop/src-tauri/src');
const pages = join(root, 'apps/desktop/src');

/* ------------------------------------------------------------ the lists */

/** FlowShip's own functions whose only job is to bring a FlowShip window forward. */
const OWN_RAISERS = ['show_main', 'show_main_now', 'show_wake_plan', 'show_onboarding', 'finish_onboarding', 'reopen', 'focus'];

/**
 * Methods that can show a window, raise it, or give it the keyboard: Tauri's
 * window API (tauri 2.12 in Cargo.lock: show, set_focus, unminimize,
 * set_always_on_top, set_focusable, set_fullscreen) and the dialog plugin's
 * panels. `self.show(` in a file that defines its own `fn show` is that
 * function, not a window's.
 */
const METHODS = ['show', 'set_focus', 'unminimize', 'set_always_on_top', 'set_focusable', 'set_fullscreen', 'blocking_show', 'blocking_pick_file', 'blocking_pick_folder', 'blocking_save_file', 'SetFocus'];

/** Platform calls by their names: AppKit selectors and Win32 functions. */
const TOKENS = ['orderFrontRegardless', 'makeKeyAndOrderFront', 'makeKeyWindow', 'makeMainWindow', 'orderFront', 'activateIgnoringOtherApps', 'activateWithOptions', 'SetForegroundWindow', 'BringWindowToTop', 'SetActiveWindow', 'SwitchToThisWindow',
  // tauri-nspanel's own names for the same AppKit calls.
  'order_front_regardless', 'make_key_window', 'make_key_and_order_front', 'make_main_window'];

/** Making a window at all. */
const BUILDERS = ['WebviewWindowBuilder::new', 'WebviewWindowBuilder::from_config', 'WebviewWindow::builder', 'WindowBuilder::new'];

/** ShowWindow flags that hide; they bring nothing forward and are not counted. */
const SHOW_WINDOW_HIDES = new Set(['SW_HIDE', 'SW_MINIMIZE', 'SW_SHOWMINNOACTIVE', 'SW_FORCEMINIMIZE']);

/**
 * Every such call in the app: [file and function, call, count, class, why].
 * - "activates": takes the keyboard or brings FlowShip forward. Its function is "forward".
 * - "quiet": shows a panel that cannot take the keyboard (the queue, the indicator, the bubble).
 * - "other-app": brings another app forward, in Watch mode only; no FlowShip window.
 * - "typing": a panel takes the keyboard for a field the person clicked into, without
 *   bringing FlowShip forward. Its function, and everything that reaches it, may not be
 *   an approval path or the notch's show and hover path.
 */
const CALLS = [
  // The main window and onboarding: the only places that raise a FlowShip window.
  ['ui.rs show_main', 'show_main_now', 1, 'activates', 'the main window, asked for by its callers below'],
  ['ui.rs show_main_now', 'WebviewWindowBuilder::new', 1, 'activates', 'makes the main window when it does not exist yet'],
  ['ui.rs show_main_now', 'focus', 1, 'activates', 'the main window comes forward'],
  ['ui.rs show_onboarding', 'WebviewWindowBuilder::new', 1, 'activates', 'the onboarding window, at first launch'],
  ['ui.rs show_onboarding', 'focus', 1, 'activates', 'the onboarding window comes forward'],
  ['ui.rs finish_onboarding', 'show_main_now', 1, 'activates', 'onboarding ends in the main window'],
  ['lesson/mod.rs create', 'WebviewWindowBuilder::new', 1, 'quiet', 'the lesson window, made hidden and unfocused ahead of time'],
  ['lesson/mod.rs show', 'focus', 1, 'activates', 'the lesson the person asked for opens, with the keyboard in its ask field'],
  ['ui.rs focus', '.unminimize(', 1, 'activates', 'the one place a FlowShip window is raised'],
  ['ui.rs focus', '.show(', 1, 'activates', 'the one place a FlowShip window is raised'],
  ['ui.rs focus', '.set_focus(', 1, 'activates', 'the one place a FlowShip window is raised'],
  ['ui.rs create_bubble', 'WebviewWindowBuilder::new', 1, 'quiet', 'the dictation bubble: made hidden, shown by show_overlay'],
  // Who asks for the main window. None of these is an approval path.
  ['ui.rs reopen', 'show_main', 1, 'activates', 'the Dock icon clicked, or FlowShip opened again: the main window'],
  ['ui.rs reopen', 'show_onboarding', 1, 'activates', 'the Dock icon clicked, or FlowShip opened again, before setup is done: setup'],
  ['lib.rs run', 'reopen', 1, 'activates', 'a second launch opens the window'],
  ['lib.rs on_run_event', 'reopen', 1, 'activates', 'a click on the Dock icon opens the window'],
  ['lib.rs setup', 'show_onboarding', 1, 'activates', 'first launch: onboarding'],
  ['latency_test.rs run', 'show_main', 1, 'activates', 'a developer ran `flowship --latency-test`: the window it measures comes up; nothing in the app calls it'],
  ['tray.rs on_menu', 'show_main', 1, 'activates', "the menu bar's Open"],
  ['updater.rs check_in_background', 'show_main', 1, 'activates', 'an update the user asked about'],
  ['updater.rs install_in_background', 'show_main', 1, 'activates', "the menu bar's update item the user pressed; shows why an install failed"],
  ['commands.rs dictation_action', 'show_main', 1, 'activates', 'a button the user pressed'],
  ['commands.rs dictation_action', '"navigate"', 1, 'activates', 'a button the user pressed'],
  ['commands.rs system_complete_onboarding', 'finish_onboarding', 1, 'activates', 'the last onboarding step'],
  ['code/mod.rs code_pick_project', '.blocking_pick_folder(', 1, 'activates', 'the folder panel, from a button the user pressed in Code'],
  ['wake.rs open_code', 'show_main', 1, 'activates', "a coding request opens Code. The person's own starts there. A heard one is asked about in the queue first and reaches this only after the person's own Allow (heard_flow)."],
  ['wake.rs open_code', '"navigate"', 1, 'activates', 'the same'],
  ['wake.rs run', 'show_wake_plan', 1, 'activates', "the person's own request that Flow cannot do at all: said where they can act on it; never an approval"],
  ['wake.rs show', 'show_wake_plan', 1, 'activates', "a heard request Flow cannot do, after the person's own Allow on its card in the queue"],
  ['agent/obvious.rs cannot', 'show_wake_plan', 1, 'activates', "Obvious mode handed the rest of the person's own request to the full agent, which cannot do it at all: said where they can act on it, as wake.rs run does; never an approval, never for a heard request (those run through wake.rs run_legs, which calls nothing that raises a window), and never for an obvious part itself"],
  ['wake.rs heard_flow', '.show(', 1, 'activates', "`host.show`, reached only on Ok(true): the person's own Allow on the card"],
  ['agent.rs show_wake_plan', 'show_main', 1, 'activates', 'a request Flow cannot do at all; never an approval'],
  ['agent.rs show_wake_plan', '"navigate"', 1, 'activates', 'the same'],
  ['agent.rs agent_open_note', 'show_main', 1, 'activates', 'Tell Flow, pressed by the user'],
  ['agent.rs agent_open_note', '"navigate"', 1, 'activates', 'the same'],
  // Panels that cannot take the keyboard.
  ['platform/macos/overlay.rs order_native_window', 'orderFrontRegardless', 1, 'quiet', 'orders a non-activating panel in front without making it key (show_overlay)'],
  ['platform/macos/overlay.rs show_overlay', 'order_front_regardless', 1, 'quiet', 'the same, through tauri-nspanel: in front, never key'],
  ['platform/macos/overlay.rs set_overlay_typing', 'make_key_window', 1, 'typing', 'Tell Flow, or the notch chat field: the panel takes the keyboard after the person clicked into its field; it stays non-activating, so FlowShip never comes forward'],
  ['platform/macos/overlay.rs set_overlay_typing', 'order_front_regardless', 1, 'quiet', 'keeps the panel in front while it takes the keyboard'],
  ['platform/macos/overlay.rs give_back_typing', 'order_front_regardless', 1, 'quiet', 'the panel comes back at once after ordering out handed the keyboard to the app in front; it never takes the keyboard'],
  ['notch.rs create', 'WebviewWindowBuilder::from_config', 1, 'quiet', 'the notch window: focus false and focusable false (checked below), made hidden, shown by show_overlay'],
  ['notch.rs notch_settings', 'show_main', 1, 'activates', "the notch panel's Settings, a button the person pressed; never the show or hover path (checked below)"],
  ['notch.rs notch_settings', '"navigate"', 1, 'activates', 'the same'],
  ['platform/windows/overlay.rs show_overlay', 'ShowWindow(SW_SHOWNOACTIVATE)', 1, 'quiet', 'shows without activating'],
  ['platform/windows/overlay.rs show_overlay', 'SetWindowPos(SWP_SHOWWINDOW|SWP_NOACTIVATE)', 1, 'quiet', 'keeps it on top without activating'],
  ['platform/windows/overlay.rs make_overlay', '.set_focusable(', 1, 'quiet', 'set to false: the overlay can never take the keyboard'],
  ['platform/windows/overlay.rs make_overlay', '.set_always_on_top(', 1, 'quiet', 'above other windows, with WS_EX_NOACTIVATE'],
  ['platform/windows/overlay.rs create_other', 'WebviewWindowBuilder::new', 1, 'quiet', "the indicator's window on another monitor: not focused, not focusable"],
  ['approvals.rs create', 'WebviewWindowBuilder::from_config', 1, 'quiet', 'the queue window: focus false and focusable false (checked below)'],
  ['agent/overlay.rs create', 'WebviewWindowBuilder::new', 1, 'quiet', "the indicator's window: made hidden, shown by show_overlay"],
  // Other apps, in Watch mode only.
  ['platform/macos/layers.rs bring_back', 'activateWithOptions', 1, 'other-app', "after a Watch task the app the person was in comes back to the front, as Flow found it (agent.rs give_back_front); never FlowShip"],
  ['uia/macos.rs activate', 'activateWithOptions', 1, 'other-app', 'Watch mode brings the app Flow works in forward; Ghost mode never calls it (Uia::bring_forward)'],
  ['uia/macos.rs bring_up', 'activateWithOptions', 1, 'other-app', "Flow's open tool, for an app that already runs: Watch mode brings that app forward, never started a second time; Ghost mode never calls it, and FlowShip itself is refused before it (uia::opening)"],
  ['uia/windows.rs activate', 'SetForegroundWindow', 1, 'other-app', 'Watch mode brings the app Flow works in forward; Ghost mode never calls it (Uia::bring_forward)'],
  ['uia/windows.rs activate', 'ShowWindow(SW_RESTORE)', 1, 'other-app', "the same: the other app's minimized window is restored first"],
  ['uia/windows.rs focus', '.SetFocus(', 1, 'other-app', "UI Automation's focus on an element of another app"],
];

/** The approval paths. A file with no list: all of it. */
const APPROVAL_PATHS = [
  { file: 'approvals.rs', fns: null },
  { file: 'agent.rs', fns: ['agent_approve', 'agent_deny', 'answer_mcp', 'queue_waiting_steps', 'answer_step', 'unqueue_step', 'take_queued', 'ghost_use_app_now'] },
  { file: 'agent/task.rs', fns: ['permitted', 'ask_user', 'ask_person', 'ask_queued', 'ask_card'] },
  { file: 'mcp/mod.rs', fns: ['client_changed', 'ask', 'settled', 'answer', 'mcp_stop', 'queue_request'] },
  { file: 'mcp/server.rs', fns: ['client_ok', 'ask_user', 'ask_person_only', 'ask_with', 'answer', 'set_client'] },
  { file: 'uia/mod.rs', fns: ['ghost_gate', 'use_app_now'] },
  // A heard request that waits for the person: the card and the wait for its answer.
  { file: 'wake.rs', fns: ['held_request', 'asked', 'ask'] },
];

/**
 * The notch surface's show and hover path: none of these may reach a call that
 * takes the keyboard. A file with no list: all of it. The chat field's own
 * commands (notch_typing, notch_ask) are left out on purpose; closing the
 * panel and a click away are in, and may only give the keyboard back.
 */
const NOTCH_QUIET = [
  {
    file: 'notch.rs',
    fns: ['start', 'create', 'show_once', 'set_allowed', 'notice', 'notch_ready', 'notch_trace', 'notch_motion', 'motion_line', 'screens_changed', 'surface', 'place', 'surface_frame', 'shape_bounds', 'parse_demo', 'demo_from_args', 'voice_level', 'notch_surface', 'notch_region', 'hover_step', 'clicks_step', 'on_shape', 'contains', 'tell', 'sync_clicks', 'pointer_at', 'moved', 'watch_pointer', 'dismiss', 'clicked', 'lost_key', 'release', 'hand_back', 'typing_off', 'escape', 'sync_click_watch', 'notch_open', 'click_watch', 'click_away', 'dismiss_step', 'release_step', 'release_reason'],
  },
  { file: 'platform/macos/notch.rs', fns: null },
  // Flow's pointer companion: it follows the notch and never takes the keyboard or a click.
  { file: 'companion.rs', fns: null },
];

/** The notch page: the only code that may ask for the keyboard, and the function it must be in. */
const NOTCH_PAGE = { file: 'apps/desktop/src/components/notch/controller.ts', asks: ['this.ports.typing(true)', 'this.ports.noteBegin()'], only: 'fieldDown' };

/** What a page may not use: the window API can show a window and give it the keyboard. */
const PAGE_WINDOW_API = [/@tauri-apps\/api\/window\b/, /@tauri-apps\/api\/webviewWindow\b/, /plugin:window\|/, /\bgetCurrentWindow\s*\(/, /\bgetCurrentWebviewWindow\s*\(/];

/* ------------------------------------------------------------ reading Rust */

const isIdent = (c) => c !== undefined && /[A-Za-z0-9_]/.test(c);

/** The source with the inside of every string, char and comment blanked; same length, same lines. */
export function mask(src) {
  const out = src.split('');
  const blank = (from, to) => {
    for (let i = from; i < to && i < out.length; i++) if (out[i] !== '\n') out[i] = ' ';
  };
  const n = src.length;
  let i = 0;
  while (i < n) {
    const c = src[i];
    const d = src[i + 1];
    if (c === '/' && d === '/') {
      const e = src.indexOf('\n', i);
      const end = e < 0 ? n : e;
      blank(i, end);
      i = end;
    } else if (c === '/' && d === '*') {
      let depth = 1;
      let j = i + 2;
      while (j < n && depth > 0) {
        if (src[j] === '/' && src[j + 1] === '*') {
          depth++;
          j += 2;
        } else if (src[j] === '*' && src[j + 1] === '/') {
          depth--;
          j += 2;
        } else j++;
      }
      blank(i, j);
      i = j;
    } else if ((c === 'r' || (c === 'b' && d === 'r')) && !isIdent(src[i - 1]) && /^b?r#*"/.test(src.slice(i, i + 12))) {
      let j = i + (c === 'b' ? 2 : 1);
      let hashes = 0;
      while (src[j] === '#') {
        hashes++;
        j++;
      }
      const close = `"${'#'.repeat(hashes)}`;
      const e = src.indexOf(close, j + 1);
      const end = e < 0 ? n : e;
      blank(j + 1, end);
      i = end + close.length;
    } else if (c === '"') {
      let j = i + 1;
      while (j < n && src[j] !== '"') j += src[j] === '\\' ? 2 : 1;
      blank(i + 1, j);
      i = j + 1;
    } else if (c === "'") {
      const m = /^'(\\[^\n]*?|[^'\\\n])'/.exec(src.slice(i, i + 14));
      if (m) {
        blank(i + 1, i + m[0].length - 1);
        i += m[0].length;
      } else i++;
    } else i++;
  }
  return out.join('');
}

/** From `from`, the index just past the item that starts there: to its `;`, or to the end of its `{ ... }`. */
function itemEnd(masked, from) {
  let round = 0;
  let square = 0;
  for (let i = from; i < masked.length; i++) {
    const c = masked[i];
    if (c === '(') round++;
    else if (c === ')') round--;
    else if (c === '[') square++;
    else if (c === ']') square--;
    else if (c === ';' && round <= 0 && square <= 0) return i + 1;
    else if (c === '{' && round <= 0 && square <= 0) {
      let depth = 1;
      let j = i + 1;
      for (; j < masked.length && depth > 0; j++) {
        if (masked[j] === '{') depth++;
        else if (masked[j] === '}') depth--;
      }
      return j;
    }
  }
  return masked.length;
}

/**
 * Takes out every item marked `#[cfg(test)]` (a tests module, a test-only
 * function), wherever it stands, and keeps everything after it. Returns the
 * masked text and the original, both with those items blanked.
 */
export function withoutTests(src) {
  const masked = mask(src).split('');
  const original = src.split('');
  const text = masked.join('');
  const attr = /#\[cfg\(\s*(?:test|all\(\s*test\b[^\]]*)\s*\)\]/g;
  let m;
  while ((m = attr.exec(text))) {
    let at = m.index + m[0].length;
    // Further attributes on the same item.
    for (;;) {
      const more = /^\s*#\[[^\]]*\]/.exec(text.slice(at));
      if (!more) break;
      at += more[0].length;
    }
    const end = itemEnd(text, at);
    for (let i = m.index; i < end; i++) {
      if (masked[i] !== '\n') masked[i] = ' ';
      if (original[i] !== '\n') original[i] = ' ';
    }
    attr.lastIndex = end;
  }
  return { masked: masked.join(''), original: original.join('') };
}

/** Every `fn name ... { body }` in a file: its name and where its body is. Declarations without a body are skipped. */
function functions(masked) {
  const out = [];
  const re = /\bfn\s+([A-Za-z_][A-Za-z0-9_]*)\b/g;
  let m;
  while ((m = re.exec(masked))) {
    let round = 0;
    let square = 0;
    let open = -1;
    for (let i = m.index + m[0].length; i < masked.length; i++) {
      const c = masked[i];
      if (c === '(') round++;
      else if (c === ')') round--;
      else if (c === '[') square++;
      else if (c === ']') square--;
      else if (c === ';' && round <= 0 && square <= 0) break;
      else if (c === '{' && round <= 0 && square <= 0) {
        open = i;
        break;
      }
    }
    if (open < 0) continue;
    let depth = 1;
    let i = open + 1;
    for (; i < masked.length && depth > 0; i++) {
      if (masked[i] === '{') depth++;
      else if (masked[i] === '}') depth--;
    }
    out.push({ name: m[1], start: open + 1, end: i - 1 });
  }
  return out;
}

/** The folder a file's child modules live in: `a.rs` keeps them in `a/`, `mod.rs` and `lib.rs` next to it. */
function childDir(file) {
  const base = file.split('/').pop();
  return base === 'mod.rs' || base === 'lib.rs' ? dirname(file) : file.replace(/\.rs$/, '');
}

/** The arguments of the call whose `(` is at `open`, split at top-level commas. */
function callArgs(text, open) {
  const args = [];
  let depth = 0;
  let start = open + 1;
  for (let i = open; i < text.length; i++) {
    const c = text[i];
    if (c === '(' || c === '[' || c === '{') depth++;
    else if (c === ')' || c === ']' || c === '}') {
      depth--;
      if (depth === 0) {
        args.push(text.slice(start, i).trim());
        return args;
      }
    } else if (c === ',' && depth === 1) {
      args.push(text.slice(start, i).trim());
      start = i + 1;
    }
  }
  return args;
}

/** The value of `const NAME: T = value;` in a file, or null. */
function constValue(text, name) {
  const m = new RegExp(`\\bconst\\s+${name}\\s*:[^=]*=\\s*([^;]+);`).exec(text);
  return m ? m[1].trim() : null;
}

/** The calls in one function body that can show, raise or focus a window: { call: count }. */
function raisingCalls(body, original, definesShow) {
  const found = {};
  const add = (call) => {
    found[call] = (found[call] || 0) + 1;
  };
  for (const name of OWN_RAISERS) {
    const re = new RegExp(`(?<![\\w.])(?:[a-z_][a-z0-9_]*::)*${name}\\s*\\(`, 'g');
    while (re.exec(body)) add(name);
  }
  for (const name of METHODS) {
    const re = new RegExp(`([A-Za-z0-9_)\\]?]*)\\.${name}\\s*\\(`, 'g');
    let m;
    while ((m = re.exec(body))) {
      // `self.show(` where the file has its own `fn show`: that function, followed as a callee.
      const before = body.slice(Math.max(0, m.index - 1), m.index + m[1].length);
      if (name === 'show' && definesShow && /(^|[^\w.])self$/.test(before)) continue;
      add(`.${name}(`);
    }
  }
  for (const name of TOKENS) {
    const re = new RegExp(`(?<![\\w])${name}(?![\\w])`, 'g');
    while (re.exec(body)) add(name);
  }
  for (const name of BUILDERS) {
    const re = new RegExp(`(?<![\\w])${name}\\s*\\(`, 'g');
    while (re.exec(body)) add(name);
  }
  const show = /(?<![\w.])ShowWindow\s*\(/g;
  let m;
  while ((m = show.exec(body))) {
    const flag = (callArgs(body, m.index + m[0].length - 1)[1] || '').replace(/^.*::/, '');
    if (!SHOW_WINDOW_HIDES.has(flag)) add(`ShowWindow(${flag})`);
  }
  const pos = /(?<![\w.])SetWindowPos\s*\(/g;
  while ((m = pos.exec(body))) {
    const flags = callArgs(body, m.index + m[0].length - 1).pop() || '';
    if (/\bSWP_SHOWWINDOW\b/.test(flags)) add(/\bSWP_NOACTIVATE\b/.test(flags) ? 'SetWindowPos(SWP_SHOWWINDOW|SWP_NOACTIVATE)' : 'SetWindowPos(SWP_SHOWWINDOW)');
  }
  // The main window is told to change its page: a string, so it is read from the unmasked text.
  let at = -1;
  while ((at = original.indexOf('"navigate"', at + 1)) >= 0) if (body[at] === '"') add('"navigate"');
  return found;
}

/* ------------------------------------------------------------ the analysis */

/**
 * `rust`: Map of file (relative to the app's src) to its text. `page`: Map
 * of page file to its text. Returns the problems, and what was counted.
 */
export function analyze(rust, page) {
  const problems = [];
  const files = new Set(rust.keys());
  const all = [];
  const texts = new Map();

  /** The file of a module path from a folder, or null. */
  const moduleFile = (dir, segments) => {
    const rel = [dir, ...segments].filter((s) => s && s !== '.').join('/');
    for (const candidate of [`${rel}.rs`, `${rel}/mod.rs`]) if (files.has(candidate)) return candidate;
    return null;
  };

  /** The functions a body calls that this check can place: same file, `self.`/`Self::`, and module paths. */
  const callees = (file, body) => {
    const out = new Set();
    const re = /(?<![\w.])((?:[a-z_][a-z0-9_]*::)*)([a-z_][a-z0-9_]*)\s*\(|(?:self\.|Self::)([a-z_][a-z0-9_]*)\s*\(/g;
    let m;
    while ((m = re.exec(body))) {
      if (m[3]) {
        out.add(`${file} ${m[3]}`);
        continue;
      }
      const path = m[1] ? m[1].split('::').filter(Boolean) : [];
      const name = m[2];
      // The platform layer calls the system's own module through `imp::` (macos or windows): followed below.
      if (path.length === 1 && path[0] === 'imp' && file.startsWith('platform/')) {
        out.add(`IMP ${name}`);
        continue;
      }
      if (!path.length) {
        out.add(`${file} ${name}`);
        continue;
      }
      let dir;
      let rest = path;
      if (path[0] === 'crate') {
        dir = '';
        rest = path.slice(1);
      } else if (path[0] === 'super') {
        dir = dirname(childDir(file));
        rest = path.slice(1);
        if (file.endsWith('mod.rs')) dir = dirname(dirname(file));
      } else if (path[0] === 'self') {
        dir = childDir(file);
        rest = path.slice(1);
      } else {
        dir = childDir(file);
      }
      const target = rest.length ? moduleFile(dir === '.' ? '' : dir, rest) : file;
      if (target) out.add(`${target} ${name}`);
    }
    return out;
  };

  for (const [file, src] of rust) {
    // A file of tests is skipped, but only when its parent says it is one.
    if (file === 'tests.rs' || file.endsWith('/tests.rs')) {
      const dir = dirname(file);
      const parent = [`${dir}.rs`, `${dir}/mod.rs`, dir ? '' : 'lib.rs'].filter(Boolean).find((p) => rust.has(p));
      const declared = parent && /#\[cfg\(\s*(?:test|all\(\s*test\b[^\]]*)\s*\)\]\s*mod\s+tests\s*;/.test(mask(rust.get(parent)));
      if (!declared) problems.push(`${file} is skipped as a file of tests, but its parent module does not declare it with #[cfg(test)]. Rename it or declare it as tests.`);
      continue;
    }
    const { masked, original } = withoutTests(src);
    texts.set(file, masked);
    const fns = functions(masked);
    const definesShow = fns.some((f) => f.name === 'show');
    for (const f of fns) {
      // A nested function's body is its own.
      const chars = masked.slice(f.start, f.end).split('');
      for (const inner of fns) {
        if (inner !== f && inner.start > f.start && inner.end <= f.end) for (let i = inner.start; i < inner.end; i++) if (chars[i - f.start] !== '\n') chars[i - f.start] = ' ';
      }
      const body = chars.join('');
      const padded = ' '.repeat(f.start) + body;
      all.push({ file, name: f.name, key: `${file} ${f.name}`, body, calls: raisingCalls(padded, original, definesShow), callees: callees(file, body) });
    }
  }

  // `imp::name` in the platform layer is that function in either system's module.
  for (const f of all) {
    for (const key of [...f.callees]) {
      if (!key.startsWith('IMP ')) continue;
      f.callees.delete(key);
      const name = key.slice(4);
      for (const g of all) if (g.name === name && /^platform\/(macos|windows)(\.rs|\/)/.test(g.file)) f.callees.add(g.key);
    }
  }

  // 1. Every call is listed, by function, call and count.
  const listed = new Map();
  for (const [key, call, count, cls] of CALLS) listed.set(`${key} | ${call}`, { count, cls, seen: 0 });
  const found = new Map();
  for (const f of all) for (const [call, count] of Object.entries(f.calls)) found.set(`${f.key} | ${call}`, (found.get(`${f.key} | ${call}`) || 0) + count);
  for (const [id, count] of found) {
    const [key, call] = id.split(' | ');
    const entry = listed.get(id);
    if (!entry) problems.push(`${key} calls ${call}, which can bring a window forward or give it the keyboard, and is not listed. Decide what it is (activates, quiet, other-app) and add it to CALLS with the reason.`);
    else if (count !== entry.count) problems.push(`${key} calls ${call} ${count} time${count === 1 ? '' : 's'}; CALLS allows ${entry.count}. A new call in a listed function is a new decision: check it and update the count.`);
    if (entry) entry.seen = count;
  }
  for (const [id, entry] of listed) if (!entry.seen) problems.push(`CALLS lists ${id.replace(' | ', ' calling ')}, which is not in the code any more. Remove the line.`);

  // 2. Forward: a function with an "activates" call, and everything that reaches one.
  const activates = (f) => Object.keys(f.calls).some((call) => (listed.get(`${f.key} | ${call}`) || { cls: 'activates' }).cls === 'activates');
  const forward = new Set(all.filter(activates).map((f) => f.key));
  for (let grew = true; grew; ) {
    grew = false;
    for (const f of all) {
      if (forward.has(f.key)) continue;
      if ([...f.callees].some((key) => forward.has(key))) {
        forward.add(f.key);
        grew = true;
      }
    }
  }
  // Keyboard: forward, and everything that reaches a "typing" call too.
  const types = (f) => Object.keys(f.calls).some((call) => (listed.get(`${f.key} | ${call}`) || { cls: 'activates' }).cls === 'typing');
  const keyboard = new Set([...forward, ...all.filter(types).map((f) => f.key)]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const f of all) {
      if (keyboard.has(f.key)) continue;
      if ([...f.callees].some((key) => keyboard.has(key))) {
        keyboard.add(f.key);
        grew = true;
      }
    }
  }
  let checked = 0;
  for (const { file, fns } of APPROVAL_PATHS) {
    const inFile = all.filter((f) => f.file === file);
    const chosen = fns ? inFile.filter((f) => fns.includes(f.name)) : inFile;
    if (fns) for (const name of fns) if (!inFile.some((f) => f.name === name)) problems.push(`${file}: fn ${name} is missing; update this check with the approval path's new name.`);
    for (const f of chosen) {
      checked++;
      if (activates(f)) problems.push(`${file} fn ${f.name} (an approval path) brings a window forward itself.`);
      else if (types(f)) problems.push(`${file} fn ${f.name} (an approval path) gives a panel the keyboard itself.`);
      const through = [...f.callees].filter((key) => key !== f.key && keyboard.has(key));
      if (through.length) problems.push(`${file} fn ${f.name} (an approval path) calls ${through.join(', ')}, which bring${through.length === 1 ? 's' : ''} a window forward or give${through.length === 1 ? 's' : ''} it the keyboard.`);
    }
  }

  // 4. The notch's show and hover path takes nothing.
  let notchChecked = 0;
  for (const { file, fns } of NOTCH_QUIET) {
    if (!files.has(file)) {
      problems.push(`${file} is gone; update NOTCH_QUIET with the notch surface's files.`);
      continue;
    }
    const inFile = all.filter((f) => f.file === file);
    const chosen = fns ? inFile.filter((f) => fns.includes(f.name)) : inFile;
    if (fns) for (const name of fns) if (!inFile.some((f) => f.name === name)) problems.push(`${file}: fn ${name} is missing; update NOTCH_QUIET with the notch's new name.`);
    for (const f of chosen) {
      notchChecked++;
      if (activates(f) || types(f)) problems.push(`${file} fn ${f.name} (the notch's show and hover path) takes the keyboard or brings a window forward itself.`);
      const through = [...f.callees].filter((key) => key !== f.key && keyboard.has(key));
      if (through.length) problems.push(`${file} fn ${f.name} (the notch's show and hover path) calls ${through.join(', ')}, which can take the keyboard or bring a window forward.`);
    }
  }
  const notchRs = rust.get('notch.rs') || '';
  for (const needed of ['focus: spec.focused', 'focusable: spec.focusable', 'from_config(app, &config)', 'make_overlay(&window, spec.interactive)', 'show_overlay(window)', 'focused: false, focusable: false']) {
    if (!notchRs.includes(needed)) problems.push(`notch.rs: the notch window is missing ${needed}.`);
  }
  // On the page, only a click into the chat field asks for the keyboard.
  const controller = page.get(NOTCH_PAGE.file);
  if (controller === undefined) problems.push(`${NOTCH_PAGE.file} is gone; update NOTCH_PAGE.`);
  else {
    const methods = [...controller.matchAll(/^ {2}(?:async |private |readonly |get )*([A-Za-z_][A-Za-z0-9_]*)\s*\(/gm)].map((m) => ({ name: m[1], at: m.index }));
    const methodAt = (index) => methods.filter((m) => m.at <= index).pop()?.name;
    for (const ask of NOTCH_PAGE.asks) {
      let at = -1;
      let seen = 0;
      while ((at = controller.indexOf(ask, at + 1)) >= 0) {
        seen++;
        const where = methodAt(at);
        if (where !== NOTCH_PAGE.only) problems.push(`${NOTCH_PAGE.file}: ${ask} is called in ${where ?? 'the module'}; only ${NOTCH_PAGE.only} (a click into the chat field) may ask for the keyboard.`);
      }
      if (!seen) problems.push(`${NOTCH_PAGE.file}: ${ask} is not there any more; update NOTCH_PAGE.`);
    }
  }
  for (const [file, src] of page) {
    if (file === 'apps/desktop/src/routes/notch.tsx' || file.startsWith('apps/desktop/src/bridge/')) continue;
    if (/\bnotchTyping\s*\(/.test(src)) problems.push(`${file} calls notchTyping; only the notch page's controller asks for the keyboard (routes/notch.tsx wires it).`);
  }

  // 3. No page uses the window API.
  for (const [file, src] of page) {
    for (const pattern of PAGE_WINDOW_API) {
      if (pattern.test(src)) problems.push(`${file} uses the window API (${pattern.source}). A page can then show a window or give it the keyboard, the queue's page included. Do it in Rust, where this check sees it.`);
    }
  }

  // The queue window is made as a panel that never takes focus.
  const queue = rust.get('approvals.rs') || '';
  for (const needed of ['focus: spec.focused', 'focusable: spec.focusable', 'from_config(app, &config)', 'make_overlay(&window, spec.interactive)', 'show_overlay(&window)']) {
    if (!queue.includes(needed)) problems.push(`approvals.rs: the queue window is missing ${needed}.`);
  }

  // Ghost mode never asks for Input Monitoring (idea 3). Under `uia/`: no call
  // or constant that asks for listen access or makes a listen-only tap, and
  // every event tap is created with the active option.
  const LISTEN_ACCESS = ['CGRequestListenEventAccess', 'IOHIDRequestAccess', 'kIOHIDRequestTypeListenEvent', 'kCGEventTapOptionListenOnly', 'ListenOnly', 'addGlobalMonitorForEvents', 'IOHIDManagerOpen', 'IOHIDDeviceOpen'];
  /** What an active tap's option may be written as. */
  const ACTIVE_OPTION = new Set(['0', 'kCGEventTapOptionDefault', 'ffi::kCGEventTapOptionDefault', 'CGEventTapOptions::Default']);
  let taps = 0;
  for (const [file, text] of texts) {
    if (!file.startsWith('uia/')) continue;
    for (const name of LISTEN_ACCESS) {
      if (new RegExp(`\\b${name}\\b`).test(text)) {
        problems.push(`${file}: ${name} would ask for Input Monitoring. Ghost mode needs Accessibility only; macOS would show its prompt over the user's app.`);
      }
    }
    const tapCall = /(?<!\bfn\s+)\b(CGEventTapCreate(?:ForPid|ForPSN)?)\s*\(/g;
    let m;
    while ((m = tapCall.exec(text))) {
      taps++;
      const args = callArgs(text, m.index + m[0].length - 1);
      const option = args[2] ?? '';
      const resolved = ACTIVE_OPTION.has(option) ? option : /^[A-Z_][A-Z0-9_]*$/.test(option) ? constValue(text, option) : null;
      if (!resolved || !ACTIVE_OPTION.has(resolved)) {
        problems.push(
          `${file}: ${m[1]} is called with the option "${option}"${resolved && resolved !== option ? ` (${resolved})` : ''}. Every event tap under uia/ must be active (kCGEventTapOptionDefault, 0): a listen-only tap needs Input Monitoring, and macOS would ask for it over the user's app.`,
        );
      }
    }
  }

  return { problems, checked, forward: forward.size, taps, found, notchChecked };
}

/* ------------------------------------------------------------ the files */

function walk(dir, keep, out = []) {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) {
      if (name !== 'node_modules') walk(path, keep, out);
    } else if (keep(name)) out.push(path);
  }
  return out;
}

function load() {
  const rust = new Map(walk(app, (n) => n.endsWith('.rs')).map((p) => [relative(app, p), readFileSync(p, 'utf8')]));
  const page = new Map(
    walk(pages, (n) => /\.(ts|tsx)$/.test(n) && !/\.test\.(ts|tsx)$/.test(n)).map((p) => [relative(root, p), readFileSync(p, 'utf8')]),
  );
  return { rust, page };
}

/* ------------------------------------------------------------ the check tests itself */

/** A copy of the files with one change: `find` in `file` becomes `put` (or `put` is added at the end). */
function seeded(files, file, find, put) {
  const src = files.get(file);
  if (src === undefined) throw new Error(`self-test: ${file} is gone; update the seeded cases.`);
  const copy = new Map(files);
  if (find === null) copy.set(file, `${src}\n${put}\n`);
  else {
    if (!src.includes(find)) throw new Error(`self-test: ${file} no longer has "${find}"; update the seeded cases.`);
    copy.set(file, src.replace(find, put));
  }
  return copy;
}

/** Each case: a name, the seeded files, and words the problem must contain. */
function selfTest({ rust, page }) {
  const failures = [];
  const clean = analyze(rust, page).problems;
  // The seeded cases only prove something when the code as it is passes.
  const cases = [
    // (a) Code after the tests module was never read.
    ['a function after the tests module', seeded(rust, 'approvals.rs', null, 'fn after_the_tests(app: &tauri::AppHandle) {\n    crate::ui::show_main(app);\n}'), page, ['approvals.rs after_the_tests calls show_main', 'approvals.rs fn after_the_tests (an approval path) brings a window forward itself']],
    // (b) A second call inside a function that is allowed to make one.
    ['a second call in an allowed function', seeded(rust, 'wake.rs', 'crate::ui::show_main(app);', 'crate::ui::show_main(app);\n    crate::ui::show_main(app);'), page, ['wake.rs open_code calls show_main 2 times; CALLS allows 1']],
    // (c) A window's own show and set_focus, and the like.
    ['a window shown and focused in an approval function', seeded(rust, 'approvals.rs', 'crate::platform::show_overlay(&window)', '{ let _ = window.show(); let _ = window.set_focus(); crate::platform::show_overlay(&window) }'), page, ['calls .show(', 'calls .set_focus(', '(an approval path) brings a window forward itself']],
    ['unminimize in the task question', seeded(rust, 'agent/task.rs', 'self.asked += 1;', 'self.asked += 1;\n        let _ = self.app.get_webview_window("main").map(|w| w.unminimize());'), page, ['agent/task.rs ask_card calls .unminimize(']],
    ['a helper that raises, reached from an approval path', seeded(rust, 'approvals.rs', null, 'fn helper_one(app: &tauri::AppHandle) {\n    helper_two(app);\n}\nfn helper_two(app: &tauri::AppHandle) {\n    crate::agent::show_wake_plan(app);\n}'), page, ['approvals.rs fn helper_one (an approval path) calls approvals.rs helper_two']],
    ['the queue panel made key on macOS', seeded(rust, 'platform/macos/overlay.rs', 'msg_send![ns_window, orderFrontRegardless]', 'msg_send![ns_window, makeKeyAndOrderFront: std::ptr::null::<objc2::runtime::AnyObject>()]'), page, ['platform/macos/overlay.rs order_native_window calls makeKeyAndOrderFront']],
    ['the panel activated on Windows', seeded(rust, 'platform/windows/overlay.rs', 'ShowWindow(hwnd, SW_SHOWNOACTIVATE)', 'ShowWindow(hwnd, SW_SHOW)'), page, ['platform/windows/overlay.rs show_overlay calls ShowWindow(SW_SHOW)']],
    ['SetForegroundWindow', seeded(rust, 'platform/windows/overlay.rs', 'ShowWindow(hwnd, SW_SHOWNOACTIVATE)', 'SetForegroundWindow(hwnd)'), page, ['calls SetForegroundWindow']],
    ['a page that focuses its own window', rust, seeded(page, 'apps/desktop/src/routes/approvals.tsx', "import { bridge }", "import { getCurrentWindow } from '@tauri-apps/api/window';\nimport { bridge }"), ['apps/desktop/src/routes/approvals.tsx uses the window API']],
    ['a call hidden behind a comment marker in a string', seeded(rust, 'approvals.rs', null, 'fn with_a_string(app: &tauri::AppHandle) {\n    let _note = "see https://example.test/ }";\n    crate::ui::show_main(app);\n}'), page, ['approvals.rs with_a_string calls show_main']],
    // The notch surface.
    ['the notch opening the main window when shown', seeded(rust, 'notch.rs', '                    show_once(&app, &window);', '                    show_once(&app, &window);\n                    crate::ui::show_main(&app);'), page, ['notch.rs fn start (the notch\'s show and hover path) calls ui.rs show_main']],
    ['the notch opening the main window when its page is ready', seeded(rust, 'notch.rs', '        show_once(&app, &window);\n    }\n}', '        show_once(&app, &window);\n        crate::ui::show_main(&app);\n    }\n}'), page, ['notch.rs notch_ready calls show_main']],
    ['the notch taking the keyboard on hover', seeded(rust, 'notch.rs', 'let _ = app.emit("notch-hover", on);', 'let _ = app.emit("notch-hover", on);\n    let _ = notch_typing(app.clone(), on);'), page, ['notch.rs fn tell (the notch\'s show and hover path) calls notch.rs notch_typing']],
    ['the notch window made focusable', seeded(rust, 'notch.rs', 'focused: false, focusable: false', 'focused: false, focusable: true'), page, ['notch.rs: the notch window is missing focused: false, focusable: false']],
    ['an approval path giving a panel the keyboard', seeded(rust, 'approvals.rs', null, 'fn typing_helper(window: &tauri::WebviewWindow) {\n    let _ = crate::platform::set_overlay_typing(window, true);\n}'), page, ['approvals.rs fn typing_helper (an approval path) calls platform/mod.rs set_overlay_typing']],
    ['the panel made key elsewhere', seeded(rust, 'platform/macos/overlay.rs', '            panel.order_front_regardless();\n            // A window ordered out', '            panel.order_front_regardless();\n            panel.make_key_window();\n            // A window ordered out'), page, ['platform/macos/overlay.rs show_overlay calls make_key_window']],
    ['the notch page asking for the keyboard on hover', rust, seeded(page, NOTCH_PAGE.file, 'if (inside) this.hover.enter();', 'if (inside) {\n      this.hover.enter();\n      void this.ports.typing(true);\n    }'), ['controller.ts: this.ports.typing(true) is called in pointer']],
  ];
  if (clean.length) failures.push(`the code as it is does not pass:\n  ${clean.join('\n  ')}`);
  for (const [name, seededRust, seededPage, words] of cases) {
    const got = analyze(seededRust, seededPage).problems;
    for (const word of words) if (!got.some((p) => p.includes(word))) failures.push(`"${name}" was not caught (expected a problem with: ${word}). Got:\n  ${got.join('\n  ') || 'no problem'}`);
  }
  // The masking itself.
  const sample = 'fn a() { let s = "} // not a comment"; /* { */ let c = \'}\'; let l: &\'static str = r#"}"#; }\n#[cfg(test)]\nmod tests { fn t() { show_main(); } }\nfn after() {}\n';
  const { masked } = withoutTests(sample);
  if (masked.includes('not a comment') || masked.includes('show_main') || !masked.includes('fn after()') || functions(masked).map((f) => f.name).join(',') !== 'a,after') failures.push(`masking is wrong: ${JSON.stringify(masked)}`);
  return { failures, seeds: cases.length };
}

/* ------------------------------------------------------------ run */

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  const files = load();
  if (process.argv.includes('--list')) {
    const { found } = analyze(files.rust, files.page);
    for (const [id, count] of [...found].sort()) console.log(`${count}  ${id}`);
    process.exit(0);
  }
  let failures;
  let seeds = 0;
  try {
    ({ failures, seeds } = selfTest(files));
  } catch (e) {
    failures = [String(e.message || e)];
  }
  if (failures.length) {
    console.error(`check-no-focus-steal: the check did not pass its own tests.\n${failures.join('\n')}`);
    process.exit(1);
  }
  const { problems, checked, forward, taps, found, notchChecked } = analyze(files.rust, files.page);
  if (problems.length) {
    console.error(problems.join('\n'));
    process.exit(1);
  }
  console.log(
    `check-no-focus-steal: ${found.size} calls that can show or raise a window are each listed by function and count; ${checked} approval functions checked against ${forward} functions that reach a window; none brings one forward or gives one the keyboard. ${notchChecked} functions of the notch's show and hover path take nothing; on its page only a click into the chat field asks for the keyboard. ${taps} event tap${taps === 1 ? '' : 's'} under uia/ checked; none asks for Input Monitoring. ${seeds} seeded mistakes were caught first.`,
  );
}
