// The plan's words cannot drift from the calculation: the site, docs/pricing.md,
// the plan list and the app's Account screen show the numbers pricing.mjs
// computes (waits by request size included), no wait is named that the
// calculation does not give, and "Unlimited" always stands next to "paced
// after heavy use".
//   node --test services/cloud/test/copy.test.mjs

import './guard.mjs';
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { calculate, copyProblems, planCards, COPY_FILES, REPO } from '../src/pricing.mjs';

const { copy, waits, table } = calculate();
const real = (rel) => readFileSync(join(REPO, rel), 'utf8');

test('the site, the doc, the plan list and the app show the calculation’s numbers', () => {
  assert.deepEqual(copyProblems(copy, real, table), []);
});

test('a wait the calculation does not give is caught, in words or in the table', () => {
  const doc = COPY_FILES.doc;
  // The figure from before the second review: true only for a short task.
  const stale = (rel) => (rel === doc ? real(rel).replace(`up to about ${copy.waitFirst} minutes`, 'up to about 30 minutes') : real(rel));
  assert.ok(copyProblems(copy, stale, table).some((p) => p.includes('30 minutes')));
  const row = table.at(-1);
  const edited = (rel) => (rel === doc ? real(rel).replace(`${row.firstStepMinutes.toFixed(1)} min |`, '30.0 min |') : real(rel));
  assert.ok(copyProblems(copy, edited, table).some((p) => p.includes('wait table')));
  const hours = (rel) => (rel === COPY_FILES.site ? real(rel).replace(new RegExp(`up\\s+to\\s+about\\s+${copy.waitOverage}\\s+hours`), 'up to about 2 hours') : real(rel));
  assert.ok(copyProblems(copy, hours, table).length > 0);
});

test('every occurrence of a figure is read: a stale later one is named even when the first is right', () => {
  const doc = COPY_FILES.doc;
  // Each case: a figure the doc states more than once, and a wrong value for it.
  for (const [phrase, wrong] of [
    [`${copy.limitKb} KB of text`, '250 KB of text'],
    [`${copy.price} a month`, '$15 a month'],
  ]) {
    const pattern = new RegExp(phrase.replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replace(/ /g, '\\s+'), 'g');
    const original = real(doc);
    const places = [...original.matchAll(pattern)];
    assert.ok(places.length >= 2, `the doc states "${phrase}" ${places.length} time(s); this test needs two or more`);
    // Change only the last occurrence; the first stays right.
    const last = places.at(-1);
    const changed = original.slice(0, last.index) + wrong + original.slice(last.index + last[0].length);
    assert.equal(changed.match(pattern)?.[0], places[0][0], 'the first occurrence is unchanged');
    const problems = copyProblems(copy, (rel) => (rel === doc ? changed : real(rel)), table);
    assert.ok(
      problems.some((p) => p.startsWith(`${doc} says "${wrong}"`)),
      `the check names the stale "${wrong}" in ${doc}; it said: ${JSON.stringify(problems)}`,
    );
  }
});

test('each plan card has at most three short lines; Free says everything is in it, Premium adds to Free', () => {
  const cards = Object.fromEntries(planCards(real(COPY_FILES.plans)));
  assert.ok(cards.free.length >= 1 && cards.free.length <= 3, `Free has ${cards.free.length} lines`);
  assert.ok(cards.premium.length >= 1 && cards.premium.length <= 3, `Premium has ${cards.premium.length} lines`);
  assert.match(cards.free[0], /^Everything in FlowShip/);
  assert.equal(cards.premium[0], 'Everything in Free.');
  assert.ok(cards.premium.some((l) => /Unlimited, paced after heavy use/.test(l)), 'the Premium card itself keeps "paced after heavy use" beside "Unlimited"');
  // A fourth line, or a long one, is caught.
  const longer = real(COPY_FILES.plans).replace("'No account needed.'", "'No account needed.', 'A fourth line.'");
  assert.ok(copyProblems(copy, (rel) => (rel === COPY_FILES.plans ? longer : real(rel)), table).some((p) => p.includes('at most 3')));
});

test('the copy check notices drift in the plan words', () => {
  const fake = Object.fromEntries(Object.keys(COPY_FILES).map((k) => [COPY_FILES[k], 'Unlimited Premium. Waits are usually seconds. $12 a month.']));
  const problems = copyProblems(copy, (rel) => fake[rel]);
  assert.ok(problems.some((p) => p.includes('usually seconds')));
  assert.ok(problems.some((p) => p.includes('paced after heavy use')));
  assert.ok(problems.some((p) => p.includes(`about ${copy.strongSteps} Agent steps`)));
});

test('the waits grow with the request size, and the longest stated wait is never understated', () => {
  for (let i = 1; i < table.length; i++) assert.ok(table[i].firstStepMinutes > table[i - 1].firstStepMinutes);
  assert.ok(Number(copy.waitFirst) >= Math.max(...table.map((t) => t.firstStepMinutes)));
  assert.ok(Number(copy.waitOverage) >= waits.overageHours);
  assert.ok(waits.stepMinutes > 1 && waits.stepMinutes < 10, `${waits.stepMinutes}`);
});

test('the longest first wait is stated per step: without "per step" the check names it', () => {
  const site = COPY_FILES.site;
  const original = real(site);
  assert.match(original.replace(/\s+/g, ' '), new RegExp(`up to about ${copy.waitFirst} minutes per step`));
  const bare = original.replace(/(up to about\s+)(\d+)(\s+minutes)\s+per step/, '$1$2$3');
  assert.notEqual(bare, original);
  const problems = copyProblems(copy, (rel) => (rel === site ? bare : real(rel)), table);
  assert.ok(problems.some((p) => p.includes(`says "up to about ${copy.waitFirst} minutes" without "per step"`)), JSON.stringify(problems));
});

test('what heavy use means is stated in numbers a person understands, tied to the calculation', () => {
  const line = `Heavy use means more than about ${copy.economicalSteps} Agent steps a day, day after day; a busy day of ${copy.workdayTasks} Agent tasks is about ${copy.workdaySteps} steps.`;
  for (const where of [COPY_FILES.site, COPY_FILES.doc]) assert.ok(real(where).replace(/\s+/g, ' ').includes(line), `${where} says: ${line}`);
  const stale = (rel) => (rel === COPY_FILES.doc ? real(rel).replace(`more than about ${copy.economicalSteps} Agent steps a day`, 'more than about 999 Agent steps a day') : real(rel));
  assert.ok(copyProblems(copy, stale, table).some((p) => p.includes('more than about 999 Agent steps a day')));
});

test('the doc’s money tables and one-line summary are the calculation’s, word for word', async () => {
  const { docLines } = await import('../src/pricing.mjs');
  const r = calculate();
  const lines = docLines(r);
  assert.deepEqual(copyProblems(copy, real, table, lines), []);
  const changed = (rel) => (rel === COPY_FILES.doc ? real(rel).replace('| Left after the payment fees |', '| Left after the fees |') : real(rel));
  assert.ok(copyProblems(copy, changed, table, lines).some((p) => p.includes('expected the line "| Left after the payment fees |')));
  // The usual-card sentence and the 31-day bound are checked too (the bound had kept a figure from before L29).
  for (const line of [lines.usual, lines.bound]) {
    const stale = (rel) => (rel === COPY_FILES.doc ? real(rel).replace(line, line.replace(/\$\d+\.\d\d/, '$9.16')) : real(rel));
    assert.ok(copyProblems(copy, stale, table, lines).some((p) => p.includes(line)), line);
  }
});
