import { describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { applyAnswer, ghostMock, sampleApprovals, withFrontKeys, type ApprovalAnswered, type ApprovalCard, type GhostEmit } from '@/bridge/areas/ghost';
import { ApprovalQueue, HEARD_LINE, VISIBLE_CARDS, choiceButtons, heading, keyHintText, sendAnswer, timeLeft } from './approvals';
import approvalsSource from './approvals.tsx?raw';

const NOW = 1_800_000_000_000;

describe('approval queue page', () => {
  it('shows each request with what, why, which app, and Allow, Deny and Allow all', () => {
    const cards = sampleApprovals(NOW);
    const html = renderToStaticMarkup(<ApprovalQueue cards={cards} onAnswer={() => {}} now={NOW} />);
    for (const card of cards) {
      expect(html).toContain(card.title.replace(/"/g, '&quot;'));
      expect(html).toContain(card.detail);
    }
    expect(html).toContain('Flow in Mail');
    expect(html).toContain('Claude Code');
    expect(html.match(/>Allow</g)).toHaveLength(3);
    expect(html.match(/>Deny</g)).toHaveLength(3);
    // A payment offers no Allow all.
    expect(html.match(/>Allow all</g)).toHaveLength(2);
    expect(html).toContain('This one always waits for your answer.');
    expect(html).toContain('5 min left');
  });

  it('offers Always for the provider on a question about personal details, and it does not always wait', () => {
    const [task] = sampleApprovals(NOW);
    const card: ApprovalCard = { ...task!, source: 'disclosure', app: undefined, title: 'Send 3 personal items to claude-haiku-5-5 on Anthropic?', choices: ['allow', 'deny', 'allowAlways'] };
    expect(choiceButtons(card).map((b) => b.label)).toEqual(['Allow', 'Deny', 'Always for Anthropic']);
    expect(choiceButtons({ ...card, title: 'Send 1 personal item?' })[2]!.label).toBe('Always for this provider');
    const html = renderToStaticMarkup(<ApprovalQueue cards={[card]} onAnswer={() => {}} now={NOW} />);
    expect(html).not.toContain('This one always waits for your answer.');
  });

  it('offers the buttons in order and names what Allow all covers', () => {
    const [task, mcp, pay] = sampleApprovals(NOW);
    expect(choiceButtons(task!).map((b) => b.label)).toEqual(['Allow', 'Deny', 'Allow all']);
    expect(choiceButtons(task!)[2]!.aria).toBe("Allow the rest of this task's steps (payments and installs still ask)");
    expect(choiceButtons(mcp!)[2]!.aria).toBe('Allow everything Claude Code asks for in the next hour');
    expect(choiceButtons(pay!).map((b) => b.choice)).toEqual(['allow', 'deny']);
    expect(heading(mcp!)).toBe('Claude Code');
    expect(heading(pay!)).toBe('Flow in Safari');
  });

  it('names the buttons of a smart parsing question by what each answer does', () => {
    const [own] = sampleApprovals(NOW);
    const card: ApprovalCard = { ...own!, id: 'intent-1', source: 'intent', app: undefined, title: 'Ask Flow to do this?', detail: 'You said: “Open Safari”.', scope: 'intent:1', choices: ['allow', 'deny'] };
    expect(choiceButtons(card).map((b) => [b.choice, b.label])).toEqual([
      ['allow', 'Ask Flow'],
      ['deny', 'Type it'],
    ]);
    const html = renderToStaticMarkup(<ApprovalQueue cards={[card]} onAnswer={() => {}} now={NOW} />);
    expect(html).toContain('>Ask Flow<');
    expect(html).toContain('>Type it<');
    expect(html).not.toContain('>Allow<');
    expect(html).not.toContain('This one always waits for your answer.');
  });

  it('sends the choice for the card', async () => {
    const [task] = sampleApprovals(NOW);
    const answer = vi.fn(async () => 1);
    await sendAnswer({ answer }, task!, 'allowAll');
    expect(answer).toHaveBeenCalledWith('demo-1', 'allowAll');
  });

  it('answers like the queue: Allow all clears its scope only, never a payment', async () => {
    const cards = sampleApprovals(NOW);
    const all = applyAnswer(cards, 'demo-1', 'allowAll');
    expect(all.left.map((c) => c.id)).toEqual(['demo-2', 'demo-3']);
    expect(applyAnswer(cards, 'demo-2', 'deny').left.map((c) => c.id)).toEqual(['demo-1', 'demo-3']);
    expect(applyAnswer(cards, 'nope', 'allow').settled).toBe(0);
    const events: ApprovalCard[][] = [];
    const mock = ghostMock(((event: string, payload: unknown) => {
      if (event === 'approvals') events.push(payload as ApprovalCard[]);
    }) as GhostEmit);
    expect(await mock.answer('demo-2', 'allow')).toBe(1);
    expect(events.at(-1)!.map((c) => c.id)).toEqual(['demo-1', 'demo-3']);
    await expect(mock.answer('demo-2', 'allow')).rejects.toThrow();
  });

  it('says on the card that a request was heard, right before the buttons, and only then', () => {
    const [own] = sampleApprovals(NOW);
    const heard: ApprovalCard = { ...own!, id: 'heard-1', title: 'Send the mail to Sam', heard: true };
    expect(HEARD_LINE).toBe('Flow heard this nearby. It did not come from your keyboard.');
    const html = renderToStaticMarkup(<ApprovalQueue cards={[heard]} onAnswer={() => {}} now={NOW} />);
    expect(html).toContain(HEARD_LINE);
    // The line stands after what and why, and before the first button.
    expect(html.indexOf(HEARD_LINE)).toBeGreaterThan(html.indexOf(heard.detail));
    expect(html.indexOf(HEARD_LINE)).toBeLessThan(html.indexOf('<button'));
    // The person's own request, and a card that says nothing about it, never show the line.
    const mine = renderToStaticMarkup(<ApprovalQueue cards={[own!, { ...own!, id: 'own-2', heard: false }]} onAnswer={() => {}} now={NOW} />);
    expect(mine).not.toContain(HEARD_LINE);
    expect(mine).not.toContain('data-heard');
    // Two cards, one heard: the line shows once, on the heard card.
    const both = renderToStaticMarkup(<ApprovalQueue cards={[own!, heard]} onAnswer={() => {}} now={NOW} />);
    expect(both.split(HEARD_LINE)).toHaveLength(2);
    expect(both.indexOf(HEARD_LINE)).toBeGreaterThan(both.indexOf('data-approval="heard-1"'));
  });

  it('shows four cards and counts the rest', () => {
    const base = sampleApprovals(NOW)[0]!;
    const many = Array.from({ length: VISIBLE_CARDS + 2 }, (_, i) => ({ ...base, id: `r${i}`, title: `Step ${i}` }));
    const html = renderToStaticMarkup(<ApprovalQueue cards={many} onAnswer={() => {}} now={NOW} />);
    expect(html.match(/data-approval=/g)).toHaveLength(VISIBLE_CARDS);
    expect(html).toContain('2 more wait');
    expect(timeLeft(NOW + 30_000, NOW)).toBe('30 s left');
    expect(timeLeft(NOW - 1, NOW)).toBe('');
  });
});

describe('allow all says what it covers', () => {
  it('uses words that are true for each kind of request', () => {
    const base = sampleApprovals(NOW)[0]!;
    const words = (source: ApprovalCard['source']) => choiceButtons({ ...base, source, client: source === 'mcp' ? 'Codex' : undefined }).find((b) => b.choice === 'allowAll')!.aria;
    expect(words('agent')).toContain('this task');
    expect(words('mcp')).toBe('Allow everything Codex asks for in the next hour');
    expect(words('buddies')).toContain('Buddies');
    expect(words('buddies')).not.toContain("task's steps");
    expect(words('disclosure')).toContain('these same details');
    expect(words('disclosure')).toContain('cloud model');
  });

  it('says on the top card only how the keyboard answers it, in key caps', () => {
    const cards = sampleApprovals(NOW);
    const html = renderToStaticMarkup(<ApprovalQueue cards={cards} onAnswer={() => {}} now={NOW} />);
    expect(html.match(/data-key-hint=/g)).toHaveLength(1);
    expect(html).toContain('aria-label="Tab to allow · Esc to deny"');
    expect(html).toContain('<kbd');
    expect(html).toContain('aria-keyshortcuts="Tab"');
    expect(html).toContain('aria-keyshortcuts="Escape"');
    // A payment or an install on top: a click allows it, Esc still denies it.
    const [, , pay] = cards;
    expect(keyHintText({ ...pay!, keys: 'click' })).toBe('Click to allow · Esc to deny');
    const buying = renderToStaticMarkup(<ApprovalQueue cards={withFrontKeys([pay!])} onAnswer={() => {}} now={NOW} />);
    expect(buying).toContain('data-key-hint="click"');
    expect(buying).not.toContain('aria-keyshortcuts="Tab"');
    // Smart parsing in its own words; keyboard answers off: no line at all.
    expect(keyHintText({ source: 'intent', keys: 'tab' })).toBe('Tab to ask Flow · Esc to type it');
    expect(keyHintText({ source: 'agent', keys: undefined })).toBeNull();
    expect(withFrontKeys(cards, false).some((c) => c.keys)).toBe(false);
    expect(withFrontKeys(cards).map((c) => c.keys)).toEqual(['tab', undefined, undefined]);
    // The page tells the app once the top card is drawn, so the keys wait out their guard from then.
    expect(approvalsSource).toContain('bridge.ghost.seen(front.id)');
  });

  it('moves the keys to the next card after an answer and says how it was answered', async () => {
    const events: ApprovalCard[][] = [];
    const answered: ApprovalAnswered[] = [];
    const mock = ghostMock(((event: string, payload: unknown) => {
      if (event === 'approvals') events.push(payload as ApprovalCard[]);
      if (event === 'approval-answered') answered.push(payload as ApprovalAnswered);
    }) as GhostEmit);
    await mock.answer('demo-1', 'allow');
    expect(events.at(-1)!.map((c) => c.keys)).toEqual(['tab', undefined]);
    await mock.answer('demo-2', 'deny');
    expect(events.at(-1)!.map((c) => [c.id, c.keys])).toEqual([['demo-3', 'click']]);
    expect(answered).toEqual([
      { answer: 'allowed', title: 'Press "Send" in Mail' },
      { answer: 'denied', title: 'Press "Export" in Keynote' },
    ]);
  });
});
