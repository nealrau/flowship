// Text Flow did not write (lead decision L37), as the extension's part of it: describe says whether a field
// holds text, shows the start of it for the person's card (never a secret's), and gives a mark that changes
// whenever the text changes and a key for the field; type gives the mark of what the field holds after it
// typed, and refuses when the field no longer holds what FlowShip was told it held.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createTools } from '../src/tools.js';
import { fakeChrome, tabWith } from './fake-chrome.js';
import { h } from './fake-dom.js';

const DRAFT = 'Hi Sam, about Friday: I can not make it, but please keep me posted on what the group decides to do.';

function gmail() {
  const body = [
    h('h1', {}, 'Re: Lunch'),
    h('form', { id: 'compose', action: '/send' },
      h('input', { id: 'to', 'aria-label': 'To', value: '' }),
      h('textarea', { id: 'body', 'aria-label': 'Message Body', value: DRAFT }),
      h('div', { id: 'rich', contenteditable: 'true', 'aria-label': 'Note' }, 'my own note'),
      h('input', { id: 'pw', type: 'password', 'aria-label': 'Password', value: 'hunter2' }),
      h('textarea', { id: 'cfg', 'aria-label': 'Config', value: ['sk', '-', 'Ab1'.repeat(8)].join('') }),
      h('button', { type: 'submit' }, 'Send')),
  ];
  // The person's tab is in a window that is not focused: Ghost mode's own guard lets Flow work there.
  const chrome = fakeChrome({ tabs: [tabWith(1, { title: 'Re: Lunch - Mail', url: 'https://mail.example/u/0/#inbox', body }, { active: false })] });
  const tools = createTools({ chrome, wait: async () => {} });
  const run = (name, args = {}) => tools.find((t) => t.name === name).run(args);
  const text = (r) => r.content.map((c) => c.text).join('\n');
  const dom = chrome.state.tabs[0].dom.document;
  const ids = async () => {
    const t = text(await run('read'));
    const id = (pattern) => t.match(pattern)[1];
    return {
      to: id(/\[(e\d+-\d+)\] text field "To"/),
      body: id(/\[(e\d+-\d+)\] text area "Message Body"/),
      rich: id(/\[(e\d+-\d+)\] text area "Note"/),
      pw: id(/\[(e\d+-\d+)\] secure text field/),
      cfg: id(/\[(e\d+-\d+)\] text area "Config"/),
      send: id(/\[(e\d+-\d+)\] button "Send"/),
    };
  };
  return { chrome, run, text, dom, ids };
}

test('describe says whether a field holds text, shows its start, and marks it', async () => {
  const { run, ids, dom } = gmail();
  const id = await ids();
  const body = (await run('describe', { element: id.body })).structuredContent;
  assert.equal(body.holds, true);
  assert.equal(body.held, `${DRAFT.slice(0, 79)}…`, 'the start of the text, cut to 80 characters');
  assert.equal(body.held.length, 80);
  assert.equal(typeof body.heldMark, 'string');
  assert.ok(!body.heldMark.includes('Sam'), 'the mark is not the text');
  assert.equal(typeof body.field, 'string');
  assert.equal(body.flowTab, false, "the person's own tab");
  assert.equal(body.title, 'Re: Lunch - Mail');

  const to = (await run('describe', { element: id.to })).structuredContent;
  assert.equal(to.holds, false, 'an empty field holds nothing');
  assert.equal(to.held, null);
  assert.notEqual(to.field, body.field, 'each field has its own key');
  assert.notEqual(to.heldMark, body.heldMark);

  const rich = (await run('describe', { element: id.rich })).structuredContent;
  assert.equal(rich.holds, true, 'an editable region counts by its text');
  assert.equal(rich.held, 'my own note');

  // The mark follows the text: the same text gives the same mark, another text another one.
  const again = (await run('describe', { element: id.body })).structuredContent;
  assert.equal(again.heldMark, body.heldMark);
  assert.equal(again.field, body.field);
  dom.getElementById('body').value = `${DRAFT} One more line.`;
  const changed = (await run('describe', { element: id.body })).structuredContent;
  assert.notEqual(changed.heldMark, body.heldMark);
  assert.equal(changed.field, body.field, 'the key is the field, not its text');

  // A control that is not a text field holds nothing to protect.
  const send = (await run('describe', { element: id.send })).structuredContent;
  assert.equal(send.holds, null);
});

test('a secret field is never read for this, and text that looks like a key is never shown', async () => {
  const { run, ids, dom } = gmail();
  const id = await ids();
  const reads = [];
  const pw = dom.getElementById('pw');
  let secret = 'hunter2';
  Object.defineProperty(pw, 'value', { get() { reads.push('read'); return secret; }, set(v) { secret = v; }, configurable: true });
  const d = (await run('describe', { element: id.pw })).structuredContent;
  assert.equal(d.secret, true);
  assert.equal(d.holds, null, 'not looked at');
  assert.equal(d.held, null);
  assert.equal(d.heldMark, null);
  assert.equal(reads.length, 0, 'the value of a secret field was never read');
  assert.ok(!JSON.stringify(d).includes('hunter2'));

  const cfg = (await run('describe', { element: id.cfg })).structuredContent;
  assert.equal(cfg.holds, true, 'it holds something');
  assert.equal(cfg.held, null, 'which is not shown');
  assert.equal(cfg.heldHidden, true);
  assert.ok(!JSON.stringify(cfg).includes('Ab1Ab1'));
});

test('type says what the field holds after it, and refuses when the field changed since FlowShip looked', async () => {
  const { run, ids, dom, text } = gmail();
  const id = await ids();
  const before = (await run('describe', { element: id.to })).structuredContent;

  // FlowShip passes the mark it judged. The field still holds that: typed, and the new mark comes back.
  let r = await run('type', { element: id.to, text: 'sam@example.test', expect: before.heldMark });
  assert.equal(r.isError, undefined, text(r));
  assert.equal(dom.getElementById('to').value, 'sam@example.test');
  assert.equal(r.structuredContent.field, before.field);
  const after = (await run('describe', { element: id.to })).structuredContent;
  assert.equal(r.structuredContent.heldMark, after.heldMark, 'the mark of what Flow left there');
  assert.notEqual(after.heldMark, before.heldMark);

  // The person writes in the field after FlowShip looked at it (the question was open, or Flow waited).
  dom.getElementById('to').value = 'sam@example.test, and my boss too';
  for (const extra of [{}, { append: true }, { then: 'return' }]) {
    r = await run('type', { element: id.to, text: 'x', expect: after.heldMark, ...extra });
    assert.equal(r.isError, true, JSON.stringify(extra));
    assert.equal(r.structuredContent.code, 'field_changed');
    assert.match(text(r), /does not hold what it held when Flow looked at it, so nothing was typed/);
  }
  assert.equal(dom.getElementById('to').value, 'sam@example.test, and my boss too', 'nothing was typed or replaced');
  assert.ok(!dom.getElementById('compose').submitted, 'Return was never pressed');

  // The draft: with the mark FlowShip judged it types; the same call with an old mark does not.
  const draft = (await run('describe', { element: id.body })).structuredContent;
  r = await run('type', { element: id.body, text: 'Thanks!', expect: 'not-the-mark' });
  assert.equal(r.structuredContent.code, 'field_changed');
  assert.equal(dom.getElementById('body').value, DRAFT);
  r = await run('type', { element: id.body, text: ' Thanks!', append: true, expect: draft.heldMark });
  assert.equal(r.isError, undefined, text(r));
  assert.equal(dom.getElementById('body').value, `${DRAFT} Thanks!`);
  // Without a mark (an older FlowShip) type works as it did.
  r = await run('type', { element: id.to, text: 'old@example.test' });
  assert.equal(r.isError, undefined);
  assert.equal(dom.getElementById('to').value, 'old@example.test');
});

test('describe says when the tab is one Flow opened in this run', async () => {
  const chrome = fakeChrome({ tabs: [tabWith(1, { title: 'Mail', body: [h('input', { id: 'm', 'aria-label': 'Compose', value: 'my draft' })] }, { active: true })], windows: [{ id: 1, focused: true }] });
  const tools = createTools({ chrome, wait: async () => {} });
  const run = (name, args = {}) => tools.find((t) => t.name === name).run(args);
  const opened = await run('open', { url: 'https://example.test/docs' });
  const own = opened.structuredContent.tab;
  const state = chrome.state.tabs.find((t) => t.id === own);
  state.dom = tabWith(own, { title: 'Docs', body: [h('input', { id: 'd', 'aria-label': 'Query', value: 'filled by the page' })] }).dom;
  const read = await run('read', { tab: own });
  const id = read.content[0].text.match(/\[(e\d+-\d+)\] text field "Query"/)[1];
  const d = (await run('describe', { tab: own, element: id })).structuredContent;
  assert.equal(d.flowTab, true);
  assert.equal(d.holds, true);
  const mine = await run('read', { tab: 1 });
  const theirs = mine.content[0].text.match(/\[(e\d+-\d+)\] text field "Compose"/)[1];
  assert.equal((await run('describe', { tab: 1, element: theirs })).structuredContent.flowTab, false);
});

test('a draft the page restores into a tab Flow opened is reported like any other, and typing over a late restore is refused', async () => {
  // The ninth review: a web app puts the person's unsent message back when its page loads, also in a tab
  // Flow opened. Whether Flow opened the tab changes nothing in what describe says about the field.
  const chrome = fakeChrome({ tabs: [tabWith(1, { title: 'Mine', body: [] }, { active: true })], windows: [{ id: 1, focused: true }] });
  const tools = createTools({ chrome, wait: async () => {} });
  const run = (name, args = {}) => tools.find((t) => t.name === name).run(args);
  const own = (await run('open', { url: 'https://chat.example/client/T1/C1' })).structuredContent.tab;
  const state = chrome.state.tabs.find((t) => t.id === own);
  const restored = 'I think we should wait with the release until';
  state.dom = tabWith(own, { title: 'general - Chat', body: [h('form', { id: 'f', action: '/post' }, h('input', { id: 'composer', 'aria-label': 'Message to #general', value: '' }), h('input', { id: 'search', 'aria-label': 'Search', value: '' }))] }).dom;
  const read = await run('read', { tab: own });
  const id = (label) => read.content[0].text.match(new RegExp(`\\[(e\\d+-\\d+)\\] text field "${label}"`))[1];
  const composer = state.dom.document.getElementById('composer');

  // The page has not restored the draft yet: the field is empty the first time it is looked at.
  const empty = (await run('describe', { tab: own, element: id('Message to #general') })).structuredContent;
  assert.equal(empty.holds, false);
  assert.equal(empty.flowTab, true);
  // The draft comes back a moment later.
  composer.value = restored;
  const filled = (await run('describe', { tab: own, element: id('Message to #general') })).structuredContent;
  assert.equal(filled.holds, true, 'a restored draft counts as text, in a tab Flow opened too');
  assert.equal(filled.held, restored);
  assert.equal(filled.field, empty.field);
  assert.notEqual(filled.heldMark, empty.heldMark);
  // FlowShip judged the empty field. Typing with that mark, by any way, is refused, and Return is not pressed.
  for (const extra of [{}, { append: true }, { append: true, then: 'return' }]) {
    const r = await run('type', { tab: own, element: id('Message to #general'), text: 'The build is green.', expect: empty.heldMark, ghost: true, ...extra });
    assert.equal(r.structuredContent.code, 'field_changed', JSON.stringify(extra));
  }
  assert.equal(composer.value, restored, 'the draft is as the page restored it');
  assert.ok(!state.dom.document.getElementById('f').submitted, 'nothing was sent');
  // A field that is empty and stays empty is typed into.
  const search = (await run('describe', { tab: own, element: id('Search') })).structuredContent;
  const r = await run('type', { tab: own, element: id('Search'), text: 'release', expect: search.heldMark, ghost: true });
  assert.equal(r.isError, undefined);
  assert.equal(state.dom.document.getElementById('search').value, 'release');
});
