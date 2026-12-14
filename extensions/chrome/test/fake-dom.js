// A small stand-in for a web page's DOM: just what src/page.js reads and does.
// Build a page with h('div', {class: 'x'}, 'text', h('button', {}, 'Save')).

export class FakeText {
  constructor(value) {
    this.nodeType = 3;
    this.nodeValue = value;
    this.parentElement = null;
  }

  get previousSibling() {
    const list = this.parentElement ? this.parentElement.childNodes : [];
    const i = list.indexOf(this);
    return i > 0 ? list[i - 1] : null;
  }
}

export class FakeElement {
  constructor(tag, attrs = {}, children = []) {
    this.nodeType = 1;
    this.tagName = tag.toUpperCase();
    this.attrs = { ...attrs };
    this.childNodes = [];
    this.parentElement = null;
    this.events = [];
    this.clicks = 0;
    this.isConnected = true;
    this._value = attrs.value ?? '';
    this._checked = attrs.checked !== undefined;
    this.onclick = null;
    this.submitted = 0;
    this.selected = attrs.selected !== undefined;
    for (const c of children) this.append(c);
  }

  append(child) {
    const node = typeof child === 'string' ? new FakeText(child) : child;
    node.parentElement = this;
    this.childNodes.push(node);
  }

  getAttribute(name) {
    return name in this.attrs ? String(this.attrs[name]) : null;
  }

  get previousSibling() {
    const list = this.parentElement ? this.parentElement.childNodes : [];
    const i = list.indexOf(this);
    return i > 0 ? list[i - 1] : null;
  }

  get id() {
    return this.attrs.id ?? '';
  }

  get hidden() {
    return this.attrs.hidden !== undefined;
  }

  get type() {
    return this.attrs.type ?? (this.tagName === 'BUTTON' ? 'submit' : 'text');
  }

  get disabled() {
    return this.attrs.disabled !== undefined;
  }

  get readOnly() {
    return this.attrs.readonly !== undefined;
  }

  get multiple() {
    return this.attrs.multiple !== undefined;
  }

  get href() {
    return this.attrs.href ? new URL(this.attrs.href, 'https://example.test/').href : '';
  }

  get action() {
    return this.attrs.action ? new URL(this.attrs.action, 'https://example.test/').href : '';
  }

  get value() {
    if (this.tagName === 'SELECT') {
      const chosen = this.options.find((o) => o.selected);
      return chosen ? chosen.value : '';
    }
    if (this.tagName === 'OPTION') return this.attrs.value ?? this.text;
    return this._value;
  }

  set value(v) {
    if (this.tagName === 'SELECT') {
      for (const o of this.options) o.selected = o.value === v;
      return;
    }
    this._value = v;
  }

  get checked() {
    return this._checked;
  }

  set checked(v) {
    this._checked = v;
  }

  get options() {
    return this.childNodes.filter((c) => c.tagName === 'OPTION');
  }

  get text() {
    return this.childNodes.map((c) => c.nodeValue ?? c.text ?? '').join('');
  }

  get textContent() {
    return this.childNodes.map((c) => (c.nodeType === 3 ? c.nodeValue : c.textContent)).join('');
  }

  set textContent(v) {
    this.childNodes = [new FakeText(v)];
    this.childNodes[0].parentElement = this;
  }

  get isContentEditable() {
    return this.attrs.contenteditable === '' || this.attrs.contenteditable === 'true';
  }

  get form() {
    for (let p = this.parentElement; p; p = p.parentElement) if (p.tagName === 'FORM') return p;
    return null;
  }

  focus() {
    this.focusCalls = (this.focusCalls || 0) + 1;
    this.ownerDocument.activeElement = this;
  }

  getBoundingClientRect() {
    const [left, top, width, height] = (this.attrs['data-rect'] || '10,10,100,20').split(',').map(Number);
    return { left, top, width, height, right: left + width, bottom: top + height };
  }

  blur() {
    if (this.ownerDocument.activeElement === this) this.ownerDocument.activeElement = this.ownerDocument.body;
  }

  scrollIntoView() {}

  scrollBy(options) {
    this.scrolled = options;
  }

  click() {
    this.clicks += 1;
    if (this.tagName === 'INPUT' && ['checkbox', 'radio'].includes(this.type)) this._checked = this.type === 'radio' ? true : !this._checked;
    if (this.onclick) this.onclick(this);
  }

  dispatchEvent(event) {
    this.events.push(event.type);
    const handler = this.handlers && this.handlers[event.type];
    if (handler) handler(event, this);
    return true;
  }

  /** Listens for one event type, as a page script does: el.on('mousedown', fn). */
  on(type, fn) {
    this.handlers = this.handlers || {};
    this.handlers[type] = fn;
    return this;
  }

  requestSubmit() {
    this.submitted += 1;
  }
}

/** Shorthand: h('a', {href: '/x'}, 'Home'). */
export const h = (tag, attrs = {}, ...children) => new FakeElement(tag, attrs, children);

/** A page: document, window, and location, ready to be put in the globals. */
export function page({ title = 'Test page', url = 'https://example.test/start', body = [] } = {}) {
  const bodyEl = new FakeElement('body', {}, body);
  const html = new FakeElement('html', {}, [bodyEl]);
  const document = {
    title,
    body: bodyEl,
    documentElement: html,
    activeElement: bodyEl,
    scrollingElement: { scrollHeight: 3200 },
    getElementById(id) {
      let found = null;
      const visit = (n) => {
        if (found || n.nodeType !== 1) return;
        if (n.id === id) found = n;
        n.childNodes.forEach(visit);
      };
      visit(html);
      return found;
    },
    getElementsByTagName(name) {
      const out = [];
      const visit = (n) => {
        if (n.nodeType !== 1) return;
        if (n.tagName.toLowerCase() === name) out.push(n);
        n.childNodes.forEach(visit);
      };
      visit(html);
      return out;
    },
    execCommand: () => false,
  };
  const stamp = (n) => {
    if (n.nodeType !== 1) return;
    n.ownerDocument = document;
    n.childNodes.forEach(stamp);
  };
  stamp(html);
  const window = {
    scrollY: 0,
    innerHeight: 800,
    innerWidth: 1200,
    scrolled: null,
    scrollBy(options) {
      this.scrolled = options;
      this.scrollY += options.top || 0;
    },
    getComputedStyle(el) {
      const style = el.attrs.style || '';
      const get = (name) => new RegExp(`(?:^|;)\\s*${name}:\\s*([^;]+)`).exec(style)?.[1].trim();
      return {
        display: /display:\s*none/.test(style) ? 'none' : 'block',
        visibility: /visibility:\s*hidden/.test(style) ? 'hidden' : 'visible',
        opacity: get('opacity') ?? '1',
        fontSize: get('font-size') ?? '16px',
        clip: get('clip') ?? '',
        clipPath: get('clip-path') ?? '',
        textIndent: get('text-indent') ?? '0px',
      };
    },
  };
  return { document, window, location: { href: url } };
}
