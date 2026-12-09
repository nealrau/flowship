// The browser tools against a stand-in for Chrome: reading a page as text, acting on it,
// opening pages in the background, and the rules (no passwords, only http and https,
// only tabs Flow opened can be closed, Ghost mode never raises a window).
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { checkedUrl, createTools } from '../src/tools.js';
import { fakeChrome, tabWith } from './fake-chrome.js';
import { h } from './fake-dom.js';

const form = () => [
  h('h1', {}, 'Sign up'),
  h('p', {}, 'Join the club. ', h('b', {}, 'It is free.')),
  h('form', { id: 'f', action: '/join' },
    h('label', { for: 'email' }, 'Email'),
    h('input', { id: 'email', type: 'email', value: 'a@b.test' }),
    h('label', { for: 'pw' }, 'Password'),
    h('input', { id: 'pw', type: 'password', value: 'hunter2' }),
    h('select', { id: 'plan', 'aria-label': 'Plan' }, h('option', { value: 'f' }, 'Free'), h('option', { value: 'p', selected: '' }, 'Pro')),
    h('input', { id: 'tos', type: 'checkbox' }),
    h('label', { for: 'tos' }, 'I agree'),
    h('button', { type: 'submit' }, 'Join now')),
  h('a', { href: '/about' }, 'About us'),
  h('div', { style: 'display:none' }, 'secret hidden text'),
  h('div', { role: 'status' }, 'Saved.'),
  h('ul', {}, h('li', {}, 'One'), h('li', {}, 'Two')),
];

function setup(extra = {}) {
  const tab = tabWith(1, { title: 'Join', url: 'https://example.test/join', body: form() }, { active: true });
  const chrome = fakeChrome({ tabs: [tab, tabWith(2, { title: 'News', url: 'https://news.test/' })], ...extra });
  const tools = createTools({ chrome, wait: async () => {} });
  const run = (name, args = {}) => tools.find((t) => t.name === name).run(args);
  const text = (r) => r.content.map((c) => c.text).join('\n');
  return { chrome, tab, run, text };
}

test('read gives headings, paragraphs, and controls with ids, and hides secrets and hidden text', async () => {
  const { run, text } = setup();
  const r = await run('read', {});
  const t = text(r);
  assert.match(t, /^Chrome tab 1, "Join" \(https:\/\/example.test\/join\)/);
  assert.match(t, /^# Sign up$/m);
  assert.match(t, /^Join the club\. It is free\.$/m);
  assert.match(t, /\[e1-\d+\] text field "Email" = "a@b.test"/);
  assert.match(t, /\[e1-\d+\] secure text field "Password" \(secret, not shown\)/);
  assert.ok(!t.includes('hunter2'), 'a password value is never shown');
  assert.match(t, /\[e1-\d+\] pop-up menu "Plan" = "Pro"/);
  assert.match(t, /\[e1-\d+\] checkbox "I agree" \(not checked\)/);
  assert.match(t, /\[e1-\d+\] button "Join now"/);
  assert.match(t, /\[e1-\d+\] link "About us" -> https:\/\/example.test\/about/);
  assert.match(t, /^status: Saved\.$/m);
  assert.match(t, /^- One$/m);
  assert.ok(!t.includes('secret hidden text'));
  assert.equal(r.structuredContent.tab, 1);
});

test('reading again makes new ids, and the old ones are stale', async () => {
  const { run, text } = setup();
  const first = text(await run('read'));
  const oldId = first.match(/\[(e1-\d+)\] button "Join now"/)[1];
  const second = text(await run('read'));
  assert.match(second, /\[e2-\d+\] button "Join now"/);
  const r = await run('click', { element: oldId });
  assert.equal(r.isError, true);
  assert.equal(r.structuredContent.code, 'stale_element');
  assert.match(text(r), /Read the page again/);
});

test('click presses a control and says what the tab shows', async () => {
  const { chrome, run, text, tab } = setup();
  const button = tab.dom.document.getElementById('f').childNodes.find((c) => c.tagName === 'BUTTON');
  button.onclick = () => {
    const live = chrome.state.tabs.find((t) => t.id === 1);
    live.url = 'https://example.test/welcome';
    live.title = 'Welcome';
  };
  const buttonId = text(await run('read')).match(/\[(e1-\d+)\] button "Join now"/)[1];
  const r = await run('click', { element: buttonId });
  assert.equal(button.clicks, 1);
  assert.match(text(r), /Pressed button "Join now"\. The tab now shows "Welcome" \(https:\/\/example.test\/welcome\)/);
  assert.equal(r.structuredContent.url, 'https://example.test/welcome');
});

test('describe says what a control is, so FlowShip can decide before it acts', async () => {
  const { run, text } = setup();
  const t = text(await run('read'));
  const button = t.match(/\[(e1-\d+)\] button "Join now"/)[1];
  const password = t.match(/\[(e1-\d+)\] secure text field/)[1];
  const d = (await run('describe', { element: button })).structuredContent;
  assert.equal(d.role, 'button');
  assert.equal(d.label, 'Join now');
  assert.equal(d.submits, true);
  assert.equal(d.kind, 'press');
  assert.equal(d.formAction, 'https://example.test/join');
  assert.match(d.context, /Email/);
  const p = (await run('describe', { element: password })).structuredContent;
  assert.equal(p.secret, true);
  assert.equal(p.kind, 'type');
});

test('type replaces a field, can append, presses Return, and never types into a password', async () => {
  const { run, text, tab } = setup();
  const t = text(await run('read'));
  const email = t.match(/\[(e1-\d+)\] text field "Email"/)[1];
  const password = t.match(/\[(e1-\d+)\] secure text field/)[1];
  const field = tab.dom.document.getElementById('email');

  let r = await run('type', { element: email, text: 'sam@example.test' });
  assert.equal(field.value, 'sam@example.test');
  assert.ok(field.events.includes('input') && field.events.includes('change'), 'the page hears the change');
  assert.match(text(r), /Typed 16 characters into "Email"/);

  await run('type', { element: email, text: '!', append: true });
  assert.equal(field.value, 'sam@example.test!');

  r = await run('type', { element: email, text: 'x@y.test', then: 'return' });
  assert.ok(field.events.includes('keydown'));
  assert.equal(tab.dom.document.getElementById('f').submitted, 1, 'Return in a field sends its form');
  assert.match(text(r), /Pressed Return/);

  r = await run('type', { element: password, text: 'hunter3' });
  assert.equal(r.isError, true);
  assert.equal(r.structuredContent.code, 'blocked');
  assert.equal(tab.dom.document.getElementById('pw').value, 'hunter2', 'the password field is untouched');
  assert.match(text(r), /never typed into/);
});

test('type refuses fields named like secrets even when they are plain text inputs', async () => {
  const chrome = fakeChrome({
    tabs: [tabWith(1, { body: [h('input', { id: 'c', type: 'text', autocomplete: 'cc-number', 'aria-label': 'Card' }), h('input', { id: 'o', type: 'text', name: 'otp_code', 'aria-label': 'Code' })] }, { active: true })],
  });
  const tools = createTools({ chrome, wait: async () => {} });
  const run = (n, a) => tools.find((t) => t.name === n).run(a);
  const t = (await run('read', {})).content[0].text;
  for (const label of ['Card', 'Code']) {
    const id = t.match(new RegExp(`\\[(e1-\\d+)\\] text field "${label}"`))[1];
    const r = await run('type', { element: id, text: '1234' });
    assert.equal(r.structuredContent.code, 'blocked', label);
  }
});

test('choose picks a pop-up option by its words and sets checkboxes', async () => {
  const { run, text, tab } = setup();
  const t = text(await run('read'));
  const plan = t.match(/\[(e1-\d+)\] pop-up menu "Plan"/)[1];
  const tos = t.match(/\[(e1-\d+)\] checkbox "I agree"/)[1];
  let r = await run('choose', { element: plan, value: 'free' });
  assert.equal(tab.dom.document.getElementById('plan').value, 'f');
  assert.match(text(r), /Chose "Free" in "Plan"/);
  r = await run('choose', { element: plan, value: 'Enterprise' });
  assert.equal(r.isError, true);
  assert.match(text(r), /No option matches "Enterprise"\. The options are: Free \| Pro/);
  await run('choose', { element: tos, value: 'true' });
  assert.equal(tab.dom.document.getElementById('tos').checked, true);
  await run('choose', { element: tos, value: 'true' });
  assert.equal(tab.dom.document.getElementById('tos').checked, true, 'already checked: no second click');
  await run('choose', { element: tos, value: 'false' });
  assert.equal(tab.dom.document.getElementById('tos').checked, false);
});

test('scroll moves the page and says where it is', async () => {
  const { run, text, tab } = setup();
  const r = await run('scroll', { direction: 'down', amount: 5 });
  assert.equal(tab.dom.window.scrolled.top, 5 * 800 * 0.2);
  assert.match(text(r), /Scrolled down\. The page is 3200 tall and shows from 800\./);
});

test('open uses a background tab and never raises Chrome', async () => {
  const { chrome, run, text } = setup();
  const r = await run('open', { url: 'https://example.test/docs' });
  assert.match(text(r), /background tab/);
  const create = chrome.log.find((e) => e[0] === 'tabs.create');
  assert.equal(create[1].active, false, 'the new tab is not made active');
  assert.equal(chrome.log.filter((e) => e[0] === 'windows.update').length, 0, 'no window is focused');
  assert.equal(chrome.log.filter((e) => e[0] === 'tabs.update' && e[2].active).length, 0);
});

test('open with nothing open makes an unfocused window', async () => {
  const { chrome, run } = setup({ windows: [] });
  await run('open', { url: 'https://example.test/' });
  const made = chrome.log.find((e) => e[0] === 'windows.create');
  assert.equal(made[1].focused, false);
});

test('foreground is the only way to bring a tab up, and only when asked', async () => {
  const { chrome, run } = setup();
  await run('open', { url: 'https://example.test/watch', foreground: true });
  assert.equal(chrome.log.find((e) => e[0] === 'tabs.create')[1].active, true);
  assert.equal(chrome.log.filter((e) => e[0] === 'windows.update').length, 1);
});

test('only web addresses open, go, and the address is checked', async () => {
  assert.equal(checkedUrl('https://example.test/a b'), null);
  assert.equal(checkedUrl('javascript:alert(1)'), null);
  assert.equal(checkedUrl('file:///etc/passwd'), null);
  assert.equal(checkedUrl('chrome://settings'), null);
  assert.equal(checkedUrl('data:text/html,hi'), null);
  assert.equal(checkedUrl('https://user:pw@example.test/'), null);
  assert.equal(checkedUrl('https://example.test/path?q=1'), 'https://example.test/path?q=1');
  assert.equal(checkedUrl('  http://example.test '), 'http://example.test/');
  const { chrome, run, text } = setup();
  for (const bad of ['javascript:alert(1)', 'chrome://extensions', 'example.test']) {
    const r = await run('open', { url: bad });
    assert.equal(r.isError, true, bad);
    assert.match(text(r), /must start with https:\/\/ or http:\/\//);
  }
  assert.equal(chrome.log.filter((e) => e[0] === 'tabs.create').length, 0);
});

test('go takes a tab to an address or back, without activating it', async () => {
  const { chrome, run, text } = setup();
  let r = await run('go', { tab: 2, url: 'https://news.test/world' });
  assert.match(text(r), /Went to https:\/\/news.test\/world/);
  const update = chrome.log.find((e) => e[0] === 'tabs.update');
  assert.deepEqual(update[2], { url: 'https://news.test/world' });
  await run('go', { tab: 2, action: 'back' });
  assert.ok(chrome.log.some((e) => e[0] === 'tabs.goBack'));
  r = await run('go', { tab: 2 });
  assert.equal(r.isError, true);
  r = await run('go', { tab: 2, url: 'https://x.test/', action: 'reload' });
  assert.equal(r.isError, true);
});

test('close only closes tabs Flow opened', async () => {
  const { chrome, run, text } = setup();
  let r = await run('close', { tab: 2 });
  assert.equal(r.structuredContent.code, 'blocked');
  assert.match(text(r), /only closes tabs it opened/);
  assert.ok(chrome.state.tabs.some((t) => t.id === 2));
  const opened = await run('open', { url: 'https://example.test/tmp' });
  const id = opened.structuredContent.tab;
  r = await run('close', { tab: id });
  assert.equal(r.isError, undefined);
  assert.ok(!chrome.state.tabs.some((t) => t.id === id));
});

test('tabs lists every tab, marks the one in front and the ones Flow opened', async () => {
  const { run, text } = setup();
  await run('open', { url: 'https://example.test/tmp' });
  const t = text(await run('tabs'));
  assert.match(t, /3 tabs:/);
  assert.match(t, /\[tab 1\] Join - https:\/\/example.test\/join \(in front\)/);
  assert.match(t, /\(opened by Flow\)/);
});

test('without access to websites the tools say how to allow it', async () => {
  const chrome = fakeChrome({ tabs: [{ id: 1, windowId: 1, active: true, status: 'complete' }], allowed: false });
  const tools = createTools({ chrome, wait: async () => {} });
  const run = (n, a = {}) => tools.find((t) => t.name === n).run(a);
  const listed = await run('tabs');
  assert.match(listed.content[0].text, /not allowed on websites yet/);
  const r = await run('read');
  assert.equal(r.isError, true);
  assert.equal(r.structuredContent.code, 'permission_missing');
  assert.match(r.content[0].text, /Allow on all sites/);
});

test('browser pages cannot be read, and a missing tab is said so', async () => {
  const chrome = fakeChrome({ tabs: [{ id: 1, windowId: 1, active: true, url: 'chrome://settings', title: 'Settings', status: 'complete' }] });
  const tools = createTools({ chrome, wait: async () => {} });
  const run = (n, a = {}) => tools.find((t) => t.name === n).run(a);
  assert.equal((await run('read')).structuredContent.code, 'unsupported');
  const empty = createTools({ chrome: fakeChrome({ tabs: [] }), wait: async () => {} });
  const r = await empty.find((t) => t.name === 'read').run({});
  assert.equal(r.structuredContent.code, 'not_found');
  await assert.rejects(() => tools.find((t) => t.name === 'read').run({ tab: 99 }), /No tab with id/);
});

test('a long page is cut and says so', async () => {
  const many = Array.from({ length: 400 }, (_, i) => h('p', {}, `Paragraph number ${i} with some words to fill the line.`));
  const chrome = fakeChrome({ tabs: [tabWith(1, { body: many }, { active: true })] });
  const tools = createTools({ chrome, wait: async () => {} });
  const r = await tools.find((t) => t.name === 'read').run({});
  assert.equal(r.structuredContent.more, true);
  assert.match(r.content[0].text, /The page has more\. Read again with more: true, or scroll\./);
  const longer = await tools.find((t) => t.name === 'read').run({ more: true });
  assert.ok(longer.structuredContent.lines.length > r.structuredContent.lines.length);
});

test('read reports the whole address of every link it read, so FlowShip can tell a link from an address Flow made up', async () => {
  const long = `/r/${'x'.repeat(150)}?q=Lunch+on+Friday#top`;
  const chrome = fakeChrome({
    tabs: [
      tabWith(1, {
        body: [
          h('a', { href: '/about' }, 'About'),
          h('a', { href: 'https://Other.example/story?id=42' }, 'Story'),
          h('a', { href: long }, 'Long'),
          h('a', { href: '/about' }, 'About again'),
          h('a', { href: 'mailto:sam@example.test' }, 'Mail'),
          h('a', { href: 'javascript:void(0)' }, 'Script'),
          h('a', { href: 'https://hidden.example/', style: 'display:none' }, 'Hidden'),
          h('span', { role: 'link' }, 'Not a real link'),
        ],
      }, { active: true }),
    ],
  });
  const tools = createTools({ chrome, wait: async () => {} });
  const r = await tools.find((t) => t.name === 'read').run({});
  assert.deepEqual(r.structuredContent.links, ['https://example.test/about', 'https://other.example/story?id=42', `https://example.test${long}`], 'whole, once each, web addresses only, and none the person cannot see');
  assert.ok(r.content[0].text.includes('…'), 'the text for the model still cuts a long address');
});

// Dropdowns pages build themselves: a button that opens a list on click, a combo box that opens on
// mousedown (react-select and its kind), and a search box whose list shows only once it has words.
function dropdownTab() {
  const show = (el) => delete el.attrs.hidden;
  const hide = (el) => (el.attrs.hidden = '');
  const size = h('button', { id: 'size', 'aria-haspopup': 'listbox', 'aria-controls': 'sizes' }, 'Medium');
  const sizes = h('ul', { id: 'sizes', role: 'listbox', hidden: '' },
    h('li', { role: 'option', id: 'small' }, 'Small'), h('li', { role: 'option' }, 'Medium'), h('li', { role: 'option', id: 'large' }, 'Large'));
  size.onclick = () => show(sizes);
  for (const o of sizes.childNodes) o.onclick = (el) => { size.childNodes[0].nodeValue = el.childNodes[0].nodeValue; hide(sizes); };
  const color = h('div', { id: 'color', role: 'combobox', 'aria-label': 'Color', 'aria-expanded': 'false', tabindex: '0' }, 'Red');
  const colors = h('div', { role: 'listbox', hidden: '' }, h('div', { role: 'option' }, 'Red'), h('div', { role: 'option', id: 'green' }, 'Green'));
  color.on('mousedown', () => show(colors));
  for (const o of colors.childNodes) o.on('mousedown', (_e, el) => { color.childNodes[0].nodeValue = el.childNodes[0].nodeValue; hide(colors); });
  const city = h('input', { id: 'city', role: 'combobox', 'aria-label': 'City', 'aria-controls': 'cities' });
  const cities = h('ul', { id: 'cities', role: 'listbox', hidden: '' }, h('li', { role: 'option', id: 'paris' }, 'Paris, France'));
  city.on('input', () => show(cities));
  cities.childNodes[0].onclick = () => (city._value = 'Paris, France');
  const tab = tabWith(1, { title: 'Shop', url: 'https://shop.test/', body: [h('h1', {}, 'Large print'), h('p', {}, 'Size: ', size), sizes, color, colors, city, cities] }, { active: true });
  const chrome = fakeChrome({ tabs: [tab] });
  const waits = [];
  const tools = createTools({ chrome, wait: async (ms) => waits.push(ms) });
  const run = (name, args = {}) => tools.find((t) => t.name === name).run(args);
  const text = (r) => r.content.map((c) => c.text).join('\n');
  return { tab, run, text, waits };
}

test('choose opens a page-built dropdown and presses its option, as a person clicks', async () => {
  const { tab, run, text, waits } = dropdownTab();
  const t = text(await run('read'));
  const size = t.match(/\[(e1-\d+)\] button "Medium"/)[1];
  const r = await run('choose', { element: size, value: 'large' });
  assert.equal(r.isError, undefined, text(r));
  assert.match(text(r), /Chose "Large" in "Medium"/);
  const doc = tab.dom.document;
  assert.equal(doc.getElementById('size').childNodes[0].nodeValue, 'Large');
  assert.deepEqual(doc.getElementById('large').events.slice(0, 4), ['pointerdown', 'mousedown', 'pointerup', 'mouseup'], 'the option gets a whole press');
  assert.ok(waits.includes(150), 'FlowShip waits for the page to draw its list');
  assert.equal(doc.getElementById('small').clicks, 0, 'the heading and other options are left alone');
});

test('choose works on a dropdown that only listens for the mouse going down', async () => {
  const { tab, run, text } = dropdownTab();
  const t = text(await run('read'));
  const color = t.match(/\[(e1-\d+)\] pop-up menu "Color"/)[1];
  const r = await run('choose', { element: color, value: 'Green' });
  assert.match(text(r), /Chose "Green" in "Color"/);
  assert.equal(tab.dom.document.getElementById('color').childNodes[0].nodeValue, 'Green');
});

test('choose types into a combo box that filters, then presses the option that shows', async () => {
  const { tab, run, text } = dropdownTab();
  const t = text(await run('read'));
  const city = t.match(/\[(e1-\d+)\] pop-up menu "City"/)[1];
  const r = await run('choose', { element: city, value: 'Paris' });
  assert.match(text(r), /Chose "Paris, France" in "City"/);
  assert.equal(tab.dom.document.getElementById('city').value, 'Paris, France');
});

test('choose names the options there are when none fits, and never guesses', async () => {
  const { run, text } = dropdownTab();
  const t = text(await run('read'));
  const size = t.match(/\[(e1-\d+)\] button "Medium"/)[1];
  const r = await run('choose', { element: size, value: 'Huge' });
  assert.equal(r.isError, true);
  assert.match(text(r), /shows no option "Huge"\. It shows: Small \| Medium \| Large\./);
});
