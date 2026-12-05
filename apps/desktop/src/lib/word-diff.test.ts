import { describe, expect, it } from 'vitest';
import { diffWords, lastDiffWork, survivingWords, words, type WordOp } from './word-diff';

/** The steps as short strings: "=a" kept, "-a" struck, "+a" added, "a>b" replaced. */
function show(before: string, after: string): string[] {
  const a = words(before);
  const b = words(after);
  return diffWords(a, b).map((op: WordOp) => {
    if (op.op === 'keep') return `=${a[op.from]}`;
    if (op.op === 'remove') return `-${a[op.from]}`;
    if (op.op === 'add') return `+${b[op.to]}`;
    return `${a[op.from]}>${b[op.to]}`;
  });
}

describe('the word difference', () => {
  const CASES: [string, string, string, string[]][] = [
    ['nothing changes', 'send it now', 'send it now', ['=send', '=it', '=now']],
    ['a word added at the end', 'send it', 'send it now', ['=send', '=it', '+now']],
    ['a word added at the start', 'it now', 'send it now', ['+send', '=it', '=now']],
    ['a word removed in the middle', 'send um it now', 'send it now', ['=send', '-um', '=it', '=now']],
    ['an edit at the start', 'um so we meet', 'so we meet', ['-um', '=so', '=we', '=meet']],
    ['an edit at the end', 'we meet at three', 'we meet at four', ['=we', '=meet', '=at', 'three>four']],
    ['a self-correction', 'meet at three actually four', 'meet at four', ['=meet', '=at', '-three', '-actually', '=four']],
    ['two edits at once', 'um meet at three uh today', 'meet at four today', ['-um', '=meet', '=at', 'three>four', '-uh', '=today']],
    ['case on one word is a replace of that word only', 'hello there friend', 'Hello there friend', ['hello>Hello', '=there', '=friend']],
    ['punctuation on one word is a replace of that word only', 'see you soon', 'see you soon.', ['=see', '=you', 'soon>soon.']],
    ['repeated words: the earlier copy stays, the repeat is struck', 'the the cat sat', 'the cat sat', ['=the', '-the', '=cat', '=sat']],
    // One rule for repeats: the earlier copy stays and the later one is struck, at the start, the middle and the end.
    ['repeats at the start and the end: the earlier copy stays', 'I I think so so', 'I think so', ['=I', '-I', '=think', '=so', '-so']],
    ['a repeat in the middle: the earlier copy stays', 'we will will go', 'we will go', ['=we', '=will', '-will', '=go']],
    ['everything replaced', 'a b c', 'x y', ['a>x', 'b>y', '-c']],
    ['from nothing', '', 'hello world', ['+hello', '+world']],
    ['to nothing', 'hello world', '', ['-hello', '-world']],
    ['scratch that', 'I will be late scratch that I am on my way', 'I am on my way', ['=I', '-will', '-be', '-late', '-scratch', '-that', '-I', '=am', '=on', '=my', '=way']],
    ['a rewrite in the middle', 'can you like send me the the deck', 'Can you send me the deck?', ['can>Can', '=you', '-like', '=send', '=me', '=the', '-the', 'deck>deck?']],
  ];

  for (const [name, before, after, expected] of CASES) {
    it(name, () => {
      expect(show(before, after)).toEqual(expected);
    });
  }

  it('the words not struck are always exactly the new text', () => {
    const texts = [
      'um so let us meet at three actually four',
      'So let us meet at four.',
      'so so so let us meet',
      'Let us meet. At four, then.',
      '',
      'four four four',
      'a b c d e f g',
      'g f e d c b a',
      'the the the',
    ];
    for (const before of texts) {
      for (const after of texts) {
        const b = words(after);
        expect(survivingWords(b, diffWords(words(before), b)), `${before} -> ${after}`).toEqual(b);
      }
    }
  });

  it('each old word is kept, struck or replaced exactly once', () => {
    const a = words('one two three two one four');
    const b = words('two one five three one');
    const ops = diffWords(a, b);
    const from = ops.flatMap((op) => ('from' in op ? [op.from] : [])).sort((x, y) => x - y);
    expect(from).toEqual(a.map((_, i) => i));
  });

  it('splits on any white space and keeps punctuation on its word', () => {
    expect(words('  Hello,\n world.  ')).toEqual(['Hello,', 'world.']);
  });

  it('is fast: 400 words well under 2 ms, a few edits or every word changed', () => {
    const vocabulary = ['the', 'meeting', 'is', 'at', 'four', 'and', 'we', 'will', 'bring', 'numbers', 'for', 'Q4', 'so', 'please', 'send'];
    const long = Array.from({ length: 400 }, (_, i) => vocabulary[(i * 7) % vocabulary.length] as string);
    const edited = long.slice();
    for (const at of [3, 50, 120, 121, 250, 399]) edited[at] = `${edited[at]}!`;
    edited.splice(200, 2);
    const different = long.map((w, i) => `${w}${i % 3}`);
    // The fastest of 40 runs: what the code costs, without what else the machine was doing. A shared CI
    // runner is slower and busier than a person's computer, and a median there missed 2 ms by 0.02 ms.
    const fastest = (f: () => void) => {
      f();
      let best = Infinity;
      for (let k = 0; k < 40; k += 1) {
        const t = performance.now();
        f();
        best = Math.min(best, performance.now() - t);
      }
      return best;
    };
    // The work, which does not depend on how busy the machine is: a table of at most 400 by 400 cells,
    // and as much again for pairing a gap.
    diffWords(long, edited);
    expect(lastDiffWork()).toBeLessThanOrEqual(400 * 400);
    diffWords(long, different);
    expect(lastDiffWork()).toBeLessThanOrEqual(2 * 400 * 400 + 800);
    // The time, on a loaded machine too.
    expect(fastest(() => diffWords(long, edited))).toBeLessThan(2);
    expect(fastest(() => diffWords(long, different))).toBeLessThan(2);
    expect(survivingWords(edited, diffWords(long, edited))).toEqual(edited);
  });

  it('a small edit costs little work', () => {
    const long = Array.from({ length: 400 }, (_, i) => `w${i}`);
    const edited = long.slice();
    edited[200] = 'changed';
    diffWords(long, edited);
    expect(lastDiffWork()).toBeLessThan(1_000);
  });

  it('splits Japanese and Chinese into words, with punctuation on its word', () => {
    const ja = words('今日は良い天気です。');
    expect(ja.length).toBeGreaterThan(2);
    expect(ja.join('')).toBe('今日は良い天気です。');
    expect(ja[ja.length - 1]?.endsWith('。')).toBe(true);
    const zh = words('我们明天见');
    expect(zh.length).toBeGreaterThan(1);
    expect(zh.join('')).toBe('我们明天见');
    // Spaced languages are unchanged.
    expect(words('Hello, world.')).toEqual(['Hello,', 'world.']);
  });
});
