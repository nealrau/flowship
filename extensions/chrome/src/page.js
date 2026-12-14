// What runs inside a web page. The extension injects `flowPage` with
// chrome.scripting.executeScript, which sends the function's source to the page,
// so it must stand alone: everything it uses is declared inside it, and it
// reads only the page's own `document` and `window`. It carries no logic from
// anywhere else (no remote code): the package holds all of it.
//
// One function, several operations (`op`):
//   read      the page as text, the way FlowShip reads a Mac window: headings as
//             #, paragraphs, and every control as `[e3-12] button "Save"`; and the
//             address of every link it read, whole, so FlowShip can tell a link on
//             the page from an address Flow made up
//   describe  what one control is, so FlowShip can decide whether to ask first
//   click, type, choose, scroll   act on one control
//
// Password fields and other secrets are never read and never typed into.

export function flowPage(op, args) {
  'use strict';
  args = args || {};
  const MAX_LABEL = 80;
  const MAX_VALUE = 160;
  const MAX_PARAGRAPH = 1200;
  const MAX_IDS = 500;
  const SKIP = new Set(['script', 'style', 'noscript', 'template', 'head', 'svg', 'canvas', 'iframe', 'object', 'embed', 'link', 'meta']);
  const BLOCK = new Set(['address', 'article', 'aside', 'blockquote', 'body', 'dd', 'details', 'div', 'dl', 'dt', 'fieldset', 'figcaption', 'figure', 'footer', 'form', 'header', 'hr', 'li', 'main', 'nav', 'ol', 'p', 'pre', 'section', 'table', 'tr', 'td', 'th', 'thead', 'tbody', 'tfoot', 'summary', 'legend', 'menu', 'ul', 'br', 'option']);
  const ROLE_NAMES = { button: 'button', link: 'link', checkbox: 'checkbox', radio: 'radio', tab: 'tab', menuitem: 'menu item', menuitemcheckbox: 'menu item', menuitemradio: 'menu item', switch: 'checkbox', textbox: 'text field', searchbox: 'text field', combobox: 'pop-up menu', option: 'option', slider: 'slider', treeitem: 'row', listbox: 'list' };
  const SECRET_AUTOCOMPLETE = /(^|\s)(cc-|one-time-code|current-password|new-password)/i;
  // Words in a single-line field's own label or name that mark it as asking for a secret, as whole words, with
  // punctuation and camelCase turned into spaces ("user_pin", "authCode"). Every phrase of the Mac rule
  // (SECRET_FIELDS in crates/flowship-core/src/ui_risk.rs) is here; a test checks that.
  const SECRET_WORDS = new RegExp(
    '(^|\\s)(' +
      [
        'password', 'passwords', 'passwd', 'pass word', 'passcode', 'pass code', 'passphrase', 'passkey', 'pin', 'pin code', 'pin number',
        '(verification|security|authentication|authenticator|auth|access|login|log in|sign in|signin|sms|text message|one time|onetime|backup|recovery|confirmation|2fa|mfa|two factor|2 step|two step) (code|key|token|pin)',
        'one time password', 'otp', 'totp', 'hotp', '2fa', 'mfa', 'two factor', 'cvv', 'cvc', 'csc', 'card number', 'credit card number', 'card security code',
        'ssn', 'social security', 'secret', 'secret key', 'api key', 'private key', 'access token', 'token', 'seed phrase', 'mnemonic', 'recovery phrase',
        'passwort', 'kennwort', 'mot de passe', 'contrasena', 'contrase\u00f1a', 'senha', 'wachtwoord',
      ].join('|') +
      ')(\\s|$)',
    'i',
  );
  // A wallet's recovery words or a key: these make any box a secret one, wherever they are in its own words
  // (SECRET_BOXES in ui_risk.rs).
  const SECRET_BOX_WORDS = /(^|\s)(seed phrase|recovery phrase|private key|secret key|mnemonic|recovery key)(\s|$)/i;
  // Words a box's label is often padded with, which say nothing about what goes in it (BOX_FILLER in ui_risk.rs).
  const BOX_FILLER = new Set(['enter', 'paste', 'your', 'the', 'here', 'below', 'a', 'an']);
  const asWords = (text) => String(text == null ? '' : text).replace(/([a-z0-9])([A-Z])/g, '$1 $2').replace(/[_\-.:/\[\]()#]+/g, ' ').replace(/\s+/g, ' ').trim();

  const state = (globalThis.__flowshipPage = globalThis.__flowshipPage || { gen: 0, ids: new Map() });
  const tidy = (s) => String(s == null ? '' : s).replace(/\s+/g, ' ').trim();
  const clip = (s, n) => (s.length > n ? s.slice(0, n - 1) + '…' : s);
  const tag = (el) => (el.tagName || '').toLowerCase();
  const attr = (el, name) => (el.getAttribute ? el.getAttribute(name) : null);
  const cs = (el) => {
    try {
      return window.getComputedStyle(el);
    } catch {
      return null;
    }
  };

  // Pieces of text the person cannot see, left out of every reading; the reading says how many.
  state.hiddenTexts = state.hiddenTexts || 0;

  // Whether the person cannot see this element: not shown, see-through, as small as a dot, clipped away,
  // or placed outside the page. `forLabel` keeps text made for screen readers only (a 1 pixel box, or
  // placed off to the side), because that is what a control with no visible words is named by.
  function hidden(el, forLabel) {
    if (el.hidden === true || attr(el, 'aria-hidden') === 'true') return true;
    const t = tag(el);
    if (t === 'input' && attr(el, 'type') === 'hidden') return true;
    const style = cs(el);
    if (style) {
      if (style.display === 'none' || style.visibility === 'hidden' || style.visibility === 'collapse') return true;
      if (style.opacity !== undefined && style.opacity !== '' && parseFloat(style.opacity) < 0.05) return true;
      if (style.fontSize !== undefined && style.fontSize !== '' && parseFloat(style.fontSize) === 0) return true;
      if (!forLabel) {
        if (/rect\(\s*(0|1px)[\s,]+(0|1px)[\s,]+(0|1px)[\s,]+(0|1px)\s*\)/.test(style.clip || '')) return true;
        if (/inset\(\s*(50|100)%/.test(style.clipPath || '')) return true;
        if (style.textIndent !== undefined && parseFloat(style.textIndent) <= -999) return true;
      }
    }
    if (!forLabel && typeof el.getBoundingClientRect === 'function' && !(style && style.display === 'contents')) {
      const r = el.getBoundingClientRect();
      // (Whether a secret field has words in it is not asked: the words are its value.)
      const ownText = !(editable(el) && isSecret(el)) && Array.from(el.childNodes || []).some((c) => c.nodeType === 3 && tidy(c.nodeValue));
      if (ownText && r.width <= 1 && r.height <= 1) return true;
      // In page coordinates: left of or above the page's start can never be scrolled to.
      const x = r.left + (window.scrollX || 0);
      const y = r.top + (window.scrollY || 0);
      if (ownText && (x + r.width <= 0 || y + r.height <= 0)) return true;
    }
    return false;
  }

  // Whether an element has any words in it, for counting what the person cannot see. A secret field's words are its value, and are not looked at.
  function hasWords(el) {
    return !(editable(el) && isSecret(el)) && Boolean(tidy(el.textContent));
  }

  function textOf(el, forLabel) {
    let out = '';
    const visit = (n) => {
      if (n.nodeType === 3) out += n.nodeValue;
      else if (n.nodeType === 1 && !SKIP.has(tag(n))) {
        // The words typed into a secret field are its value: never read, whatever is asking for text. Nor is a
        // box's text that looks like a key.
        if (editable(n) && (isSecret(n) || holdsKey(n))) return;
        if (hidden(n, forLabel)) {
          if (!forLabel && hasWords(n)) state.hiddenTexts += 1;
          return;
        }
        if (tag(n) === 'img') out += ' ' + (attr(n, 'alt') || '') + ' ';
        for (const c of n.childNodes || []) visit(c);
      }
    };
    visit(el);
    return tidy(out);
  }

  // The words next to a field: the text just before it, which is often its only label.
  function nearbyText(el) {
    const grab = (node) => {
      const parts = [];
      for (let n = node.previousSibling, i = 0; n && i < 2; n = n.previousSibling, i += 1) {
        const text = n.nodeType === 3 ? tidy(n.nodeValue) : n.nodeType === 1 && !SKIP.has(tag(n)) ? textOf(n, true) : '';
        if (text) parts.unshift(clip(text, 60));
      }
      return parts.join(' ');
    };
    return grab(el) || (el.parentElement && !['body', 'html', 'form'].includes(tag(el.parentElement)) ? grab(el.parentElement) : '');
  }

  // The few words just in front of a field that has no label of its own ("PIN" before a box), which are then
  // its label. Not a heading, and nothing longer than a label: an article that mentions a token is not one.
  function labelBefore(el) {
    const before = (node) => {
      for (let n = node.previousSibling; n; n = n.previousSibling) {
        if (n.nodeType === 3 && !tidy(n.nodeValue)) continue;
        if (n.nodeType === 1 && (SKIP.has(tag(n)) || /^h[1-6]$/.test(tag(n)) || hidden(n, true))) return '';
        const text = n.nodeType === 3 ? tidy(n.nodeValue) : n.nodeType === 1 ? textOf(n, true) : '';
        return text.length <= 40 ? text : '';
      }
      return null;
    };
    const own = before(el);
    if (own !== null) return own;
    const parent = el.parentElement;
    return parent && !['body', 'html', 'form'].includes(tag(parent)) ? before(parent) || '' : '';
  }

  // Everything known about a field in words: its names, every label (by for, by nesting, by aria), its
  // placeholder and title, and the text next to it. Only for describing it; whether it is a secret goes by
  // `ownWords`.
  function fieldFacts(el) {
    return asWords([ownWords(el), nearbyText(el)].filter(Boolean).join(' '));
  }

  // A field's own label and name in words: its labels (by for, by nesting, by aria), placeholder, title, name,
  // id, and test id. Words that only sit near it do not count, except the few just in front of a field with
  // no label of its own.
  function ownWords(el) {
    const label = [attr(el, 'aria-label'), attr(el, 'placeholder'), attr(el, 'title')];
    const by = attr(el, 'aria-labelledby');
    if (by) for (const id of by.split(/\s+/)) if (document.getElementById(id)) label.push(textOf(document.getElementById(id), true));
    if (el.labels && el.labels.length) for (const l of Array.from(el.labels)) label.push(textOf(l, true));
    if (el.id && document.getElementsByTagName) {
      for (const l of Array.from(document.getElementsByTagName('label'))) if (attr(l, 'for') === el.id) label.push(textOf(l, true));
    }
    const wrap = ancestorWhere(el, (p) => tag(p) === 'label');
    if (wrap) label.push(textOf(wrap, true));
    if (!label.some((text) => tidy(text))) label.push(labelBefore(el));
    return asWords([...label, attr(el, 'name'), el.id, attr(el, 'data-testid')].filter(Boolean).join(' '));
  }

  // A field's own label as people read it: the first of its aria label, the text it is labelled by, its
  // labels, its placeholder, and its title.
  function boxLabel(el) {
    const by = attr(el, 'aria-labelledby');
    const wrap = ancestorWhere(el, (p) => tag(p) === 'label');
    const sources = [
      () => attr(el, 'aria-label'),
      () => (by ? by.split(/\s+/).map((id) => (document.getElementById(id) ? textOf(document.getElementById(id), true) : '')).join(' ') : ''),
      () => (el.labels && el.labels.length ? Array.from(el.labels).map((l) => textOf(l, true)).join(' ') : ''),
      () => (el.id && document.getElementsByTagName ? Array.from(document.getElementsByTagName('label')).filter((l) => attr(l, 'for') === el.id).map((l) => textOf(l, true)).join(' ') : ''),
      () => (wrap ? textOf(wrap, true) : ''),
      () => attr(el, 'placeholder'),
      () => attr(el, 'title'),
    ];
    for (const source of sources) {
      const text = tidy(source());
      if (text) return text;
    }
    return '';
  }

  // The words of a field's own attributes: name, id, test id, and autocomplete.
  function attributeWords(el) {
    return asWords([attr(el, 'name'), el.id, attr(el, 'data-testid'), attr(el, 'autocomplete')].filter(Boolean).join(' '));
  }

  // A multi-line box is secret when its own label is short (three words or fewer once filler words are dropped,
  // split only at spaces, so "#secret-santa" is one word) and holds a secret word, when a secret word is in its
  // own attributes, or when a wallet's words or a key are anywhere in its own words (is_secret_box in ui_risk.rs).
  // A longer label that merely contains such a word ("Comment on the token guide") is a box for writing.
  function secretBox(el, words) {
    if (SECRET_BOX_WORDS.test(words) || SECRET_WORDS.test(attributeWords(el))) return true;
    const kept = boxLabel(el)
      .split(/\s+/)
      .map((t) => t.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, '').toLowerCase())
      .filter((t) => t && !BOX_FILLER.has(t));
    return kept.length > 0 && kept.length <= 3 && SECRET_WORDS.test(kept.join(' '));
  }

  // Whether a box's text is a credential, so it is never shown (holds_credential in ui_risk.rs): a PEM block, also
  // when its lines were joined; a known key form with its real shape anywhere in it; or nothing but one token of 32
  // or more key characters that mixes letters and digits, also when wrapped over lines at one width. Ordinary text
  // ("xoxo", "sk-learn", a long hash inside a sentence, a web address) is shown.
  const KEY_FORMS = [/^(?:sk-|sk_|rk_)[A-Za-z0-9_-]{20,}$/, /^gh[pousr]_[A-Za-z0-9]{36}$/, /^github_pat_[A-Za-z0-9_]{82,}$/, /^xox[abeprs]-\d/, /^(?:AKIA|ASIA)[A-Z0-9]{16}$/];
  function holdsCredential(text) {
    const v = String(text == null ? '' : text);
    if (/-----BEGIN [A-Z0-9 ]+-----/.test(v)) return true;
    if (v.split(/[^A-Za-z0-9_-]+/).some((t) => t && KEY_FORMS.some((form) => form.test(t)))) return true;
    const jwt = (t) => {
      const parts = t.split('.');
      return parts.length === 3 && parts[0].startsWith('eyJ') && parts.every((p) => p.length >= 8);
    };
    if (v.split(/[^A-Za-z0-9_.-]+/).some(jwt)) return true;
    const chunks = v.split(/\s+/).filter(Boolean);
    if (!chunks.length) return false;
    if (chunks.length > 1) {
      const width = chunks[0].length;
      if (width < 16 || chunks.slice(0, -1).some((c) => c.length !== width) || chunks[chunks.length - 1].length > width) return false;
    }
    const token = chunks.join('');
    return token.length >= 32 && /^[A-Za-z0-9+/=_-]+$/.test(token) && /[A-Za-z]/.test(token) && /[0-9]/.test(token);
  }

  function holdsKey(el) {
    if (!textual(el) || !multiline(el)) return false;
    return holdsCredential(tag(el) === 'textarea' ? el.value : el.textContent);
  }

  function ancestorWhere(el, test) {
    for (let p = el.parentElement; p; p = p.parentElement) if (test(p)) return p;
    return null;
  }

  function inputType(el) {
    return (attr(el, 'type') || el.type || 'text').toLowerCase();
  }

  // The fields being judged right now: judging one reads the words of its labels, which may reach it again.
  const judging = new Set();

  function explicitRole(el) {
    return (attr(el, 'role') || '').toLowerCase();
  }

  // Whether people type text into it at all.
  function textual(el) {
    const t = tag(el);
    return t === 'textarea' || (t === 'input' && !['checkbox', 'radio', 'button', 'submit', 'reset', 'image', 'file', 'range', 'color'].includes(inputType(el))) || attr(el, 'contenteditable') !== null || ['textbox', 'searchbox', 'combobox'].includes(explicitRole(el));
  }

  // A box for more than one line: a text area, an editable region that is not a one-line text box, or a text
  // box that says it takes several lines.
  function multiline(el) {
    const r = explicitRole(el);
    if (tag(el) === 'textarea') return true;
    if (['textbox', 'searchbox', 'combobox'].includes(r)) return r === 'textbox' && attr(el, 'aria-multiline') === 'true';
    return tag(el) !== 'input' && editable(el);
  }

  // A box for finding things: a search input, a search box, one in a search area, or one whose own label says search.
  function searchBox(el, words) {
    if (tag(el) === 'input' && inputType(el) === 'search') return true;
    if (explicitRole(el) === 'searchbox' || ancestorWhere(el, (p) => explicitRole(p) === 'search')) return true;
    return /(^|\s)search(\s|$)/i.test(words);
  }

  // A secret field: a password field, one with a password, card, or one-time-code hint, or a single-line field
  // whose own label or name asks for a secret. A multi-line box counts only for a wallet's words or a key, and
  // a search box never does. Words that merely sit near a field do not make it secret.
  function isSecret(el) {
    const t = tag(el);
    if (t === 'input' && inputType(el) === 'password') return true;
    if (!textual(el)) return false;
    if (SECRET_AUTOCOMPLETE.test(attr(el, 'autocomplete') || '')) return true;
    if (judging.has(el)) return false;
    judging.add(el);
    try {
      const words = ownWords(el);
      if (searchBox(el, words)) return false;
      return multiline(el) ? secretBox(el, words) : SECRET_WORDS.test(words);
    } finally {
      judging.delete(el);
    }
  }

  function editable(el) {
    const ce = attr(el, 'contenteditable');
    return el.isContentEditable === true || ce === '' || ce === 'true' || ce === 'plaintext-only';
  }

  // Which kind of control this is, as a name FlowShip's rules know; null for plain content.
  function role(el) {
    const t = tag(el);
    const explicit = (attr(el, 'role') || '').toLowerCase();
    if (explicit && ROLE_NAMES[explicit]) return ROLE_NAMES[explicit];
    if (t === 'a' && attr(el, 'href') !== null) return 'link';
    if (t === 'button' || t === 'summary') return 'button';
    if (t === 'select') return el.multiple ? 'list' : 'pop-up menu';
    if (t === 'textarea') return 'text area';
    if (t === 'input') {
      const type = inputType(el);
      if (type === 'hidden') return null;
      if (type === 'button' || type === 'submit' || type === 'reset' || type === 'image') return 'button';
      if (type === 'checkbox') return 'checkbox';
      if (type === 'radio') return 'radio';
      if (type === 'range') return 'slider';
      if (type === 'file') return 'button';
      if (type === 'password') return 'secure text field';
      return 'text field';
    }
    if (editable(el)) return 'text area';
    return null;
  }

  function labelOf(el) {
    const aria = tidy(attr(el, 'aria-label'));
    if (aria) return clip(aria, MAX_LABEL);
    const by = attr(el, 'aria-labelledby');
    if (by) {
      const text = tidy(by.split(/\s+/).map((id) => (document.getElementById(id) ? textOf(document.getElementById(id), true) : '')).join(' '));
      if (text) return clip(text, MAX_LABEL);
    }
    const t = tag(el);
    if (t === 'input' || t === 'textarea' || t === 'select') {
      if (el.labels && el.labels.length) {
        const text = tidy(Array.from(el.labels).map((l) => textOf(l, true)).join(' '));
        if (text) return clip(text, MAX_LABEL);
      }
      if (el.id) {
        const forLabel = Array.from(document.getElementsByTagName ? document.getElementsByTagName('label') : []).find((l) => attr(l, 'for') === el.id);
        if (forLabel && textOf(forLabel, true)) return clip(textOf(forLabel, true), MAX_LABEL);
      }
      const wrap = ancestorWhere(el, (p) => tag(p) === 'label');
      if (wrap && textOf(wrap, true)) return clip(textOf(wrap, true), MAX_LABEL);
      if (t === 'input' && ['button', 'submit', 'reset'].includes(inputType(el))) return clip(tidy(el.value || attr(el, 'value') || inputType(el)), MAX_LABEL);
      const hint = tidy(attr(el, 'placeholder') || attr(el, 'title') || attr(el, 'alt') || attr(el, 'name'));
      return clip(hint, MAX_LABEL);
    }
    // A secret field made of editable text is named by its attributes, never by what was typed in it.
    if (editable(el) && isSecret(el)) return clip(tidy(attr(el, 'title') || attr(el, 'placeholder') || attr(el, 'name') || attr(el, 'data-testid') || 'secret field'), MAX_LABEL);
    const own = textOf(el, true);
    if (own) return clip(own, MAX_LABEL);
    return clip(tidy(attr(el, 'title') || attr(el, 'alt') || ''), MAX_LABEL);
  }

  function valueOf(el) {
    if (isSecret(el)) return null;
    const t = tag(el);
    if (t === 'select') {
      const chosen = Array.from(el.options || []).filter((o) => o.selected);
      return clip(tidy(chosen.map((o) => o.text || o.label || o.value).join(', ')), MAX_VALUE);
    }
    if (t === 'input' || t === 'textarea') {
      const type = t === 'input' ? inputType(el) : '';
      if (['checkbox', 'radio', 'button', 'submit', 'reset', 'image', 'file', 'range'].includes(type)) return type === 'range' ? tidy(el.value) : null;
      return clip(tidy(el.value), MAX_VALUE);
    }
    if (editable(el)) return clip(tidy(textOf(el)), MAX_VALUE);
    return null;
  }

  function checkedState(el) {
    const t = tag(el);
    if (t === 'input' && ['checkbox', 'radio'].includes(inputType(el))) return el.checked === true;
    const aria = attr(el, 'aria-checked');
    if (aria === 'true') return true;
    if (aria === 'false') return false;
    const sel = attr(el, 'aria-selected');
    if (sel === 'true') return true;
    return null;
  }

  function isDisabled(el) {
    return el.disabled === true || attr(el, 'aria-disabled') === 'true';
  }

  function isLive(el) {
    const r = (attr(el, 'role') || '').toLowerCase();
    const live = (attr(el, 'aria-live') || '').toLowerCase();
    return r === 'status' || r === 'alert' || live === 'polite' || live === 'assertive';
  }

  function remember(el) {
    const id = `e${state.gen}-${state.ids.size + 1}`;
    state.ids.set(id, new WeakRef(el));
    return id;
  }

  function resolve(id) {
    const ref = state.ids.get(String(id || '').trim());
    const el = ref && ref.deref();
    if (!el || el.isConnected === false) {
      const e = new Error('stale_element');
      e.code = 'stale_element';
      throw e;
    }
    return el;
  }

  function fail(code, message) {
    const e = new Error(message);
    e.code = code;
    throw e;
  }

  function read(maxChars) {
    state.gen += 1;
    state.ids = new Map();
    state.hiddenTexts = 0;
    const lines = [];
    const links = [];
    let buf = '';
    let prefix = '';
    let size = 0;
    let more = false;
    const push = (line) => {
      if (size >= maxChars) {
        more = true;
        return;
      }
      lines.push(line);
      size += line.length + 1;
    };
    const flush = () => {
      const t = tidy(buf);
      if (t) push(prefix + clip(t, MAX_PARAGRAPH));
      buf = '';
      prefix = '';
    };
    const focused = document.activeElement;
    const walk = (n) => {
      if (n.nodeType === 3) {
        buf += n.nodeValue;
        return;
      }
      if (n.nodeType !== 1) return;
      const t = tag(n);
      if (SKIP.has(t)) return;
      if (hidden(n)) {
        if (hasWords(n)) state.hiddenTexts += 1;
        return;
      }
      if (isLive(n)) {
        flush();
        const text = textOf(n);
        if (text) push('status: ' + clip(text, MAX_PARAGRAPH));
        return;
      }
      if (/^h[1-6]$/.test(t)) {
        flush();
        const text = textOf(n);
        if (text) push('#'.repeat(Number(t[1])) + ' ' + clip(text, MAX_LABEL * 2));
        return;
      }
      const kind = role(n);
      if (kind) {
        flush();
        if (state.ids.size >= MAX_IDS) {
          more = true;
          return;
        }
        const id = remember(n);
        let line = `[${id}] ${kind} "${labelOf(n).replace(/"/g, "'")}"`;
        if (isSecret(n)) line += ' (secret, not shown)';
        else if (holdsKey(n)) line += ' (looks like a key, not shown)';
        else {
          const value = valueOf(n);
          if (value) line += ` = "${value.replace(/"/g, "'")}"`;
        }
        const checked = checkedState(n);
        if (checked !== null) line += checked ? ' (checked)' : ' (not checked)';
        if (n === focused) line += ' (focused)';
        if (isDisabled(n)) line += ' (disabled)';
        if (kind === 'link' && n.href) {
          line += ' -> ' + clip(String(n.href), 100);
          const href = String(n.href);
          if (/^https?:\/\//i.test(href) && href.length <= 2048 && !links.includes(href)) links.push(href);
        }
        push(line);
        return;
      }
      if (t === 'img') {
        const alt = tidy(attr(n, 'alt'));
        if (alt) {
          flush();
          push(`image "${clip(alt, MAX_LABEL).replace(/"/g, "'")}"`);
        }
        return;
      }
      if (t === 'video' || t === 'audio') {
        flush();
        push(`${t} "${clip(tidy(attr(n, 'aria-label') || attr(n, 'title') || ''), MAX_LABEL).replace(/"/g, "'")}"`);
        return;
      }
      const block = BLOCK.has(t);
      if (block) flush();
      if (t === 'li') prefix = '- ';
      for (const c of n.childNodes || []) walk(c);
      if (block) flush();
    };
    walk(document.body || document.documentElement);
    flush();
    return { title: tidy(document.title), url: String(location.href), lines, links, more, controls: state.ids.size, hidden: state.hiddenTexts };
  }

  // What a text field holds now, for FlowShip's rule about text Flow did not write (lead decision L37). The
  // text itself as it is typed: a field's value, or an editable region's text.
  const MAX_HELD = 80;
  function fieldText(el) {
    const t = tag(el);
    if (t === 'input' || t === 'textarea') return String(el.value == null ? '' : el.value);
    return String(el.textContent == null ? '' : el.textContent);
  }

  // A mark that changes whenever the text changes, so FlowShip can tell "what Flow left there" from anything
  // else without being sent the text. Its length and a 32-bit sum: enough to notice a change, not to read it.
  function markOf(text) {
    let sum = 5381;
    for (let i = 0; i < text.length; i += 1) sum = ((sum * 33) ^ text.charCodeAt(i)) >>> 0;
    return `${text.length}-${sum.toString(16)}`;
  }

  // A key for a field within its page: its tag and where it sits. It stays the same while the page keeps its
  // shape; when the page is rebuilt it may change, and FlowShip then asks the person again.
  function fieldKey(el) {
    const steps = [];
    for (let n = el; n && n.parentElement; n = n.parentElement) {
      const siblings = Array.from(n.parentElement.childNodes || []).filter((c) => c.nodeType === 1);
      steps.push(siblings.indexOf(n));
    }
    return `${tag(el)}:${steps.reverse().join('.')}`;
  }

  // Whether the field holds text, the start of it for the person's card, its mark and its key. A secret field
  // is never looked at. Text that looks like a key or a password is never shown, only marked.
  function heldBy(el) {
    if (!textual(el) && !editable(el)) return { holds: null, held: null, heldMark: null, heldHidden: false, field: null };
    if (isSecret(el)) return { holds: null, held: null, heldMark: null, heldHidden: false, field: fieldKey(el) };
    const text = fieldText(el);
    const shown = tidy(text);
    const hidden = Boolean(shown) && holdsCredential(text);
    return { holds: Boolean(shown), held: shown && !hidden ? clip(shown, MAX_HELD) : null, heldMark: markOf(text), heldHidden: hidden, field: fieldKey(el) };
  }

  function describe(id) {
    const el = resolve(id);
    const kind = role(el) || 'element';
    const type = tag(el) === 'input' ? inputType(el) : '';
    const form = el.form || ancestorWhere(el, (p) => tag(p) === 'form');
    const submits = (tag(el) === 'button' && (attr(el, 'type') || 'submit') === 'submit' && Boolean(form)) || (tag(el) === 'input' && (type === 'submit' || type === 'image'));
    const scope = ancestorWhere(el, (p) => ['dialog', 'form', 'fieldset'].includes(tag(p)) || ['dialog', 'alertdialog'].includes((attr(p, 'role') || '').toLowerCase()));
    const around = scope || el.parentElement;
    let kindOfAction = 'press';
    if (['text field', 'text area', 'secure text field'].includes(kind)) kindOfAction = 'type';
    else if (['pop-up menu', 'slider', 'list'].includes(kind) || ['checkbox', 'radio'].includes(kind)) kindOfAction = 'set_value';
    return {
      role: kind,
      label: labelOf(el),
      context: around ? clip(textOf(around), 300) : '',
      secret: isSecret(el),
      // The field's own label and name: what FlowShip judges a secret field by, as this does.
      facts: clip(ownWords(el), 400),
      // Everything around it too, for the person and for the rules about what an action does.
      around: clip(fieldFacts(el), 400),
      autocomplete: tidy(attr(el, 'autocomplete')),
      // A box's own label as people read it, and the words of its own attributes (the rule for boxes).
      boxLabel: clip(boxLabel(el), 200),
      attributes: clip(attributeWords(el), 200),
      multiline: textual(el) && multiline(el),
      search: textual(el) && searchBox(el, ownWords(el)),
      fieldType: tag(el) === 'input' ? type : tag(el),
      kind: kindOfAction,
      submits,
      href: tag(el) === 'a' && el.href ? clip(String(el.href), 300) : '',
      // Where a form goes when this sends it: the button's own formaction, else the form's action.
      formAction: attr(el, 'formaction') !== null && el.formAction ? clip(String(el.formAction), 300) : form && form.action ? clip(String(form.action), 300) : '',
      inForm: Boolean(form),
      disabled: isDisabled(el),
      url: String(location.href),
      title: tidy(document.title),
      ...heldBy(el),
    };
  }

  function note(el, name, init) {
    const make = (Type, fallbackInit) => {
      try {
        return typeof Type === 'function' ? new Type(name, fallbackInit) : new Event(name, fallbackInit);
      } catch {
        return new Event(name, fallbackInit);
      }
    };
    const of = (Type) => (typeof Type === 'function' ? Type : Event);
    const type = name === 'input'
      ? of(typeof InputEvent === 'undefined' ? undefined : InputEvent)
      : name.startsWith('key')
        ? of(typeof KeyboardEvent === 'undefined' ? undefined : KeyboardEvent)
        : name.startsWith('pointer')
          ? of(typeof PointerEvent === 'undefined' ? (typeof MouseEvent === 'undefined' ? undefined : MouseEvent) : PointerEvent)
          : name.startsWith('mouse')
            ? of(typeof MouseEvent === 'undefined' ? undefined : MouseEvent)
            : Event;
    el.dispatchEvent(make(type, Object.assign({ bubbles: true, cancelable: true }, init || {})));
  }

  function setValue(el, value) {
    const proto = Object.getPrototypeOf(el);
    const desc = proto && Object.getOwnPropertyDescriptor(proto, 'value');
    if (desc && desc.set) desc.set.call(el, value);
    else el.value = value;
  }

  // A press the way a person's click arrives: pointer and mouse down, then up, then the click. Many
  // dropdowns (react-select, Material, Radix) open or choose on the press down and never see a bare click.
  function press(el) {
    if (el.scrollIntoView) el.scrollIntoView({ block: 'center', inline: 'nearest' });
    const at = el.getBoundingClientRect ? el.getBoundingClientRect() : null;
    const where = at ? { clientX: at.left + at.width / 2, clientY: at.top + at.height / 2 } : {};
    const mouse = Object.assign({ button: 0, buttons: 1, view: window, detail: 1 }, where);
    const pointer = Object.assign({ pointerId: 1, pointerType: 'mouse', isPrimary: true }, mouse);
    note(el, 'pointerdown', pointer);
    note(el, 'mousedown', mouse);
    if (el.focus && el.isConnected !== false) el.focus();
    note(el, 'pointerup', Object.assign({}, pointer, { buttons: 0 }));
    note(el, 'mouseup', Object.assign({}, mouse, { buttons: 0 }));
    el.click();
  }

  function click(id) {
    const el = resolve(id);
    if (isDisabled(el)) fail('unsupported', 'That control is disabled.');
    press(el);
    return { message: `Pressed ${role(el) || 'element'} "${labelOf(el)}".` };
  }

  // The option `want` names among `options`: the same words, else the only one starting with them, else the
  // only one holding them. Two that fit equally well name none: Flow never guesses between them.
  function pickOption(options, want, words) {
    const w = tidy(want).toLowerCase();
    const names = options.map((o) => tidy(words(o)).toLowerCase());
    const exact = names.findIndex((n) => n === w);
    if (exact >= 0) return options[exact];
    for (const fits of [(n) => n.startsWith(w), (n) => n.includes(w)]) {
      const found = options.filter((o, i) => names[i] && fits(names[i]));
      if (found.length === 1) return found[0];
    }
    return null;
  }

  // A dropdown a page builds itself: a combo box, or a button that says it opens a list or a menu.
  function isDropdown(el) {
    const r = explicitRole(el);
    const popup = (attr(el, 'aria-haspopup') || '').toLowerCase();
    return r === 'combobox' || ['true', 'listbox', 'menu', 'tree', 'grid', 'dialog'].includes(popup) || (attr(el, 'aria-expanded') !== null && (tag(el) === 'button' || r === 'button'));
  }

  // The options a dropdown shows now: those in the lists it names (aria-controls, aria-owns), else every
  // option, menu item, and list item of a list or menu on the page that the person can see.
  function shownOptions(el) {
    const ids = [attr(el, 'aria-controls'), attr(el, 'aria-owns')].filter(Boolean).join(' ').split(/\s+/).filter(Boolean);
    const roots = ids.map((i) => document.getElementById(i)).filter(Boolean);
    const out = [];
    const seen = new Set();
    const isOption = (n) => {
      const r = explicitRole(n);
      if (['option', 'menuitem', 'menuitemradio', 'menuitemcheckbox', 'treeitem'].includes(r)) return true;
      const list = n.parentElement && explicitRole(n.parentElement);
      return tag(n) === 'li' && ['listbox', 'menu'].includes(list);
    };
    const visit = (n, inside) => {
      if (!n || n.nodeType !== 1 || seen.has(n) || n === el || hidden(n)) return;
      seen.add(n);
      if (isOption(n) && (inside || !roots.length)) {
        if (!isDisabled(n) && tidy(textOf(n, true) || labelOf(n))) out.push(n);
        return;
      }
      for (const c of n.childNodes || []) visit(c, inside);
    };
    if (roots.length) roots.forEach((r) => visit(r, true));
    if (!out.length) visit(document.body, false);
    return out;
  }

  // Choosing in a page's own dropdown, a step at a time (FlowShip waits between steps for the page to draw):
  // open it, then press the option; a combo box that filters as you type gets the words first.
  function chooseCustom(el, value, step) {
    const words = (o) => textOf(o, true) || labelOf(o);
    const found = pickOption(shownOptions(el), value, words);
    if (found) {
      // Named before the press: a button that shows its choice is named by it afterwards.
      const chosen = tidy(words(found));
      const name = labelOf(el);
      press(found);
      return { message: `Chose "${chosen}" in "${name}".` };
    }
    if (!step) {
      press(el);
      return { pending: true, next: 'pick', message: `Opened "${labelOf(el)}".` };
    }
    if (step === 'pick' && textual(el) && !isSecret(el)) {
      if (el.focus) el.focus();
      setValue(el, value);
      note(el, 'input', { data: value, inputType: 'insertText' });
      return { pending: true, next: 'filtered', message: `Typed "${value}" into "${labelOf(el)}".` };
    }
    if (step === 'pick' || step === 'filtered') {
      const shown = shownOptions(el).map((o) => tidy(words(o))).filter(Boolean);
      if (step === 'pick' && !shown.length) return { pending: true, next: 'last', message: `Opened "${labelOf(el)}".` };
      fail('not_found', shown.length ? `"${labelOf(el)}" shows no option "${value}". It shows: ${shown.slice(0, 20).join(' | ')}.` : `"${labelOf(el)}" opened no list Flow can see. Read the page to see what it shows.`);
    }
    fail('not_found', `"${labelOf(el)}" opened no list with "${value}" in it. Read the page to see what it shows.`);
  }

  function type(id, text, then, append, expect) {
    const el = id ? resolve(id) : document.activeElement;
    if (!el || el === document.body) fail('not_found', 'No field is focused. Give the id of a field.');
    if (isSecret(el)) fail('blocked', 'That is a password or secret field. It is never typed into; ask the user to type it.');
    const t = tag(el);
    const isField = t === 'input' || t === 'textarea';
    if (!isField && !editable(el)) fail('unsupported', 'That is not a text field.');
    if (isField && ['checkbox', 'radio', 'button', 'submit', 'reset', 'file', 'image', 'range'].includes(inputType(el))) fail('unsupported', 'That is not a text field.');
    if (isDisabled(el) || el.readOnly === true) fail('unsupported', 'That field cannot be changed.');
    // FlowShip judged what the field held when it described it (and may have asked the person about it). Read
    // again right before typing: when the field holds something else by now, nothing is typed and no key is pressed.
    if (typeof expect === 'string' && expect && markOf(fieldText(el)) !== expect) {
      fail('field_changed', 'The field does not hold what it held when Flow looked at it, so nothing was typed. Read the page again.');
    }
    if (el.focus) el.focus();
    if (isField) {
      setValue(el, (append ? String(el.value || '') : '') + text);
      note(el, 'input', { data: text, inputType: 'insertText' });
      note(el, 'change');
    } else {
      if (!append) el.textContent = '';
      let done = false;
      try {
        done = document.execCommand && document.execCommand('insertText', false, text);
      } catch {
        done = false;
      }
      if (!done) {
        el.textContent = (append ? el.textContent : '') + text;
        note(el, 'input', { data: text, inputType: 'insertText' });
      }
    }
    let message = `Typed ${text.length} characters into "${labelOf(el)}".`;
    if (then === 'return') {
      note(el, 'keydown', { key: 'Enter', code: 'Enter' });
      note(el, 'keypress', { key: 'Enter', code: 'Enter' });
      const form = el.form || ancestorWhere(el, (p) => tag(p) === 'form');
      if (form && isField && t === 'input') {
        if (form.requestSubmit) form.requestSubmit();
        else if (form.submit) form.submit();
      }
      note(el, 'keyup', { key: 'Enter', code: 'Enter' });
      message += ' Pressed Return.';
    } else if (then === 'tab') {
      note(el, 'keydown', { key: 'Tab', code: 'Tab' });
      if (el.blur) el.blur();
      note(el, 'keyup', { key: 'Tab', code: 'Tab' });
      message += ' Pressed Tab.';
    }
    // What Flow left there, as a mark: FlowShip keeps it to know the field's text as this run's own.
    return { message, field: fieldKey(el), heldMark: markOf(fieldText(el)) };
  }

  function choose(id, value, step) {
    const el = resolve(id);
    if (isDisabled(el)) fail('unsupported', 'That control is disabled.');
    const t = tag(el);
    const want = tidy(value).toLowerCase();
    if (t === 'select') {
      const options = Array.from(el.options || []);
      const label = (o) => tidy(o.text || o.label || o.value).toLowerCase();
      const found = options.find((o) => label(o) === want) || options.find((o) => String(o.value).toLowerCase() === want) || options.find((o) => label(o).includes(want));
      if (!found) fail('not_found', `No option matches "${value}". The options are: ${options.slice(0, 20).map((o) => tidy(o.text || o.value)).join(' | ')}.`);
      setValue(el, found.value);
      if (found.selected !== undefined) found.selected = true;
      note(el, 'input');
      note(el, 'change');
      return { message: `Chose "${tidy(found.text || found.value)}" in "${labelOf(el)}".` };
    }
    const checkable = (t === 'input' && ['checkbox', 'radio'].includes(inputType(el))) || ['checkbox', 'switch', 'radio'].includes((attr(el, 'role') || '').toLowerCase());
    if (checkable) {
      const target = ['true', 'yes', 'on', 'checked', '1'].includes(want);
      const off = ['false', 'no', 'off', 'unchecked', '0'].includes(want);
      if (!target && !off) fail('invalid_params', 'For a checkbox or radio button, the value is true or false.');
      if ((checkedState(el) === true) !== target) el.click();
      return { message: `${target ? 'Checked' : 'Cleared'} "${labelOf(el)}".` };
    }
    if (role(el) === 'option' || role(el) === 'menu item' || role(el) === 'tab' || role(el) === 'row') {
      press(el);
      return { message: `Chose "${labelOf(el)}".` };
    }
    if (isDropdown(el)) return chooseCustom(el, value, step);
    fail('unsupported', 'That control does not have choices. Use click or type.');
  }

  function scroll(direction, amount, id) {
    const steps = Math.max(1, Math.min(50, Number(amount) || 5));
    const el = id ? resolve(id) : null;
    const page = window.innerHeight || 800;
    const wide = window.innerWidth || 1000;
    const dx = direction === 'left' ? -1 : direction === 'right' ? 1 : 0;
    const dy = direction === 'up' ? -1 : direction === 'down' ? 1 : 0;
    if (!dx && !dy) fail('invalid_params', 'direction must be up, down, left, or right.');
    const options = { left: dx * steps * wide * 0.2, top: dy * steps * page * 0.2, behavior: 'instant' };
    if (el && el.scrollBy) el.scrollBy(options);
    else window.scrollBy(options);
    const root = document.scrollingElement || document.documentElement || {};
    return { message: `Scrolled ${direction}.`, scrollY: Math.round(window.scrollY || 0), scrollHeight: Math.round(root.scrollHeight || 0), innerHeight: Math.round(page) };
  }

  try {
    switch (op) {
      case 'read':
        return { ok: true, ...read(Number(args.maxChars) || 9000) };
      case 'describe':
        return { ok: true, ...describe(args.element) };
      case 'click':
        return { ok: true, ...click(args.element) };
      case 'type':
        return { ok: true, ...type(args.element, String(args.text == null ? '' : args.text), args.then, args.append === true, args.expect) };
      case 'choose':
        return { ok: true, ...choose(args.element, args.value, args.step) };
      case 'scroll':
        return { ok: true, ...scroll(args.direction, args.amount, args.element) };
      default:
        return { ok: false, code: 'invalid_params', message: `The page has no operation ${op}.` };
    }
  } catch (e) {
    return { ok: false, code: e && e.code ? e.code : 'internal_error', message: e && e.code === 'stale_element' ? 'That element is from an earlier reading of the page. Read the page again.' : String((e && e.message) || e) };
  }
}
