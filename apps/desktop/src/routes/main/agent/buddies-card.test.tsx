// Idea 7, check 7.4: the Buddies card says in plain words that usage is used
// faster, with the estimate (labeled as one) and the ceiling, and shows the
// total usage at the end.
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { BuddiesView, reduce, totalWords, usageWords } from './buddies-card';
import { FLOW } from './flow';

describe('buddies card', () => {
  it('says before Buddies start that usage goes faster, with the estimate', () => {
    const state = reduce(undefined, { kind: 'asking', planId: 'p1', count: 3, faster: 3, total: 1.3, ceiling: 280000, measured: true });
    expect(state).toBeDefined();
    const html = renderToStaticMarkup(<BuddiesView state={state!} />);
    expect(html).toContain(`${FLOW} wants to call 3 Buddies`);
    expect(html).toContain('uses your usage about 3 times faster');
    expect(html).toContain('about 1.3 times as many tokens as working alone (an estimate from this task so far)');
    expect(html).toContain('stop on their own after about 280,000 tokens');
    expect(html).toContain('Answer in the approval list');
    expect(html).not.toContain(String.fromCharCode(0x2014));
  });

  it('follows each Buddy, then shows the whole task usage', () => {
    let state = reduce(undefined, { kind: 'asking', planId: 'p1', count: 2, faster: 2, total: 1.4, ceiling: 200000, measured: true });
    state = reduce(state, { kind: 'started', planId: 'p1', count: 2, atOnce: 2, faster: 2, total: 1.4, ceiling: 200000, measured: true });
    state = reduce(state, { kind: 'buddy', planId: 'p1', index: 1, part: 'Do problems 5 to 8', status: 'working' });
    state = reduce(state, { kind: 'buddy', planId: 'p1', index: 0, part: 'Do problems 1 to 4', status: 'done', text: 'Problems 1 to 4 done.' });
    state = reduce(state, { kind: 'buddy', planId: 'p1', index: 1, part: 'Do problems 5 to 8', status: 'failed', text: 'Groq is busy right now.' });
    state = reduce(state, { kind: 'usage', planId: 'p1', usage: { inputTokens: 12000, outputTokens: 640, cacheReadTokens: 9000 } });
    const html = renderToStaticMarkup(<BuddiesView state={state!} />);
    expect(html).toContain('2 Buddies are helping');
    expect(html).toContain('about 2 times faster');
    expect(html).toContain('Buddy 1: Do problems 1 to 4, done');
    expect(html).toContain('Buddy 2: Do problems 5 to 8, could not finish');
    expect(html).toContain('Groq is busy right now.');
    expect(html).toContain('This task used 12,000 tokens in (9,000 from the cache, which costs much less) and 640 out, with every Buddy counted.');
  });

  it('says plainly when Buddies did not start, and labels a rough estimate', () => {
    const state = reduce(reduce(undefined, { kind: 'asking', planId: 'p1', count: 3, faster: 3, total: 1.6, ceiling: 300000, measured: false }), { kind: 'declined', planId: 'p1' });
    const html = renderToStaticMarkup(<BuddiesView state={state!} />);
    expect(html).toContain(`${FLOW} does the task alone`);
    expect(usageWords(4, 0.9, 100000, false)).toBe(
      'While they work, this task uses your usage about 4 times faster. In total it should use about the same number of tokens as working alone (a rough estimate, since the task had just started). Buddies stop on their own after about 100,000 tokens.',
    );
    expect(totalWords({ inputTokens: 10, outputTokens: 2 })).toBe('This task used 10 tokens in and 2 out, with every Buddy counted.');
  });
});
